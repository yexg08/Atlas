"""Detect and stage an upstream release without executing upstream code."""
import argparse
import hashlib
import json
import os
import re
import subprocess
from pathlib import Path
from urllib.parse import quote
from urllib.request import Request, urlopen

REPOSITORY = "gelenmedya/rustyfiles"
REMOTE = f"https://github.com/{REPOSITORY}.git"
STATE = Path("packaging/rustyfiles-upstream.json")
COMMIT = re.compile(r"[0-9a-f]{40}")
TAG = re.compile(r"v?(\d+\.\d+\.\d+)")
LOCALE = re.compile(r"crates/rf-app/locales/[A-Za-z][A-Za-z0-9-]*\.json")
SUBTREE = "rustyfiles"
PLACEHOLDER = re.compile(r"\{[^{}]*\}")


def git(*args, check=True):
    return subprocess.run(["git", *args], check=check, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def api(endpoint):
    request = Request(f"https://api.github.com/repos/{REPOSITORY}/{endpoint}",
                      headers={"Accept": "application/vnd.github+json", "User-Agent": "Atlas-upstream"})
    if token := os.environ.get("GH_TOKEN"):
        request.add_header("Authorization", f"Bearer {token}")
    with urlopen(request, timeout=25) as response:
        return json.load(response)


def commit_for_tag(tag):
    obj = api("git/ref/tags/" + quote(tag, safe=""))["object"]
    for _ in range(3):
        sha = obj.get("sha", "")
        if not COMMIT.fullmatch(sha):
            raise ValueError("Invalid Git object identity")
        if obj.get("type") == "commit":
            return sha
        if obj.get("type") != "tag":
            break
        obj = api(f"git/tags/{sha}")["object"]
    raise ValueError("Tag does not resolve to a commit")


def version_tuple(version):
    return tuple(map(int, version.split(".")))


def low_risk(changes):
    return bool(changes) and all(status == "M" and LOCALE.fullmatch(path)
                                 and not path.endswith("/_source.json") for status, path in changes)


def regular_locale_tree(revision, paths):
    for relative in paths:
        entry = git("ls-tree", "-z", revision, "--", relative).stdout
        if not entry.startswith(b"100644 blob ") or entry.count(b"\0") != 1:
            return False
    return True


def validate_locale_changes(paths):
    for relative in paths:
        path = f"{SUBTREE}/{relative}"
        before = json.loads(git("show", f"HEAD:{path}").stdout)
        after = json.loads(Path(path).read_bytes())
        if not isinstance(before, dict) or not isinstance(after, dict) or before.keys() != after.keys():
            return False
        if not valid_translation(before, after):
            return False
    return True


def valid_translation(before, after):
    if isinstance(before, dict) and isinstance(after, dict):
        return before.keys() == after.keys() and all(valid_translation(before[key], value) for key, value in after.items())
    if not isinstance(before, str) or not isinstance(after, str) or len(after) > 8000:
        return False
    if before == after:
        return True
    return (sorted(PLACEHOLDER.findall(before)) == sorted(PLACEHOLDER.findall(after))
            and not re.search(r"rustyfiles|argus|https?://|file:|powershell|\.exe\b|[\x00-\x08\x0e-\x1f]", after, re.I))


def changed_paths(old, new):
    fields = git("diff", "--name-status", "--no-renames", "-z", old, new).stdout.decode("utf-8").split("\0")
    fields = [field for field in fields if field]
    if len(fields) % 2:
        raise ValueError("Unexpected diff format")
    changes = list(zip(fields[::2], fields[1::2]))
    for _, path in changes:
        if not path or path.startswith(("/", "\\")) or "\\" in path or any(p in ("", ".", "..") for p in path.split("/")):
            raise ValueError("Invalid source path")
    return changes


def prepare(args):
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    base = json.loads(STATE.read_text(encoding="utf-8"))
    if base.get("repository") != REPOSITORY or not COMMIT.fullmatch(base.get("commit", "")):
        raise ValueError("Invalid upstream baseline")
    release = api("releases/latest")
    match = TAG.fullmatch(release.get("tag_name", ""))
    if not match or release.get("draft") or release.get("prerelease"):
        raise ValueError("The upstream release is not a stable version")
    version = match[1]
    target = commit_for_tag(release["tag_name"])
    head = git("rev-parse", "HEAD").stdout.decode().strip()
    report = {"base": base, "release": version, "commit": target, "atlas_head": head,
              "release_url": f"https://github.com/{REPOSITORY}/releases/tag/{release['tag_name']}"}
    outputs = {"ready": "false", "atlas_head": head, "patch_sha": ""}
    if version_tuple(version) <= version_tuple(base["version"]):
        report["status"] = "up-to-date"
        return report, outputs
    comparison = api(f"compare/{base['commit']}...{target}")
    if comparison.get("status") != "ahead" or comparison.get("merge_base_commit", {}).get("sha") != base["commit"]:
        report["status"] = "review-required: upstream history diverged"
        return report, outputs
    git("fetch", "--no-tags", "--no-recurse-submodules", "--depth=1", REMOTE, base["commit"], target)
    changes = changed_paths(base["commit"], target)
    report["changed_files"] = [{"status": status, "path": path} for status, path in changes]
    patch = git("diff", "--binary", "--full-index", "--no-renames", base["commit"], target).stdout
    upstream_patch = output / "upstream.patch"
    upstream_patch.write_bytes(patch)
    approved = bool(args.approved_commit) and args.approved_commit == target
    if args.approved_commit and not approved:
        report["status"] = "review-required: approved commit differs from latest"
        return report, outputs
    paths = [path for _, path in changes]
    safe = low_risk(changes) and regular_locale_tree(base["commit"], paths) and regular_locale_tree(target, paths)
    if not safe and not approved:
        report["status"] = "review-required: code, build, dependency or other non-translation changes"
        return report, outputs
    if not changes:
        report["status"] = "review-required: empty upstream change"
        return report, outputs
    applied = git("apply", "--3way", "--index", f"--directory={SUBTREE}", "--whitespace=nowarn", str(upstream_patch), check=False)
    if applied.returncode:
        report["status"] = "review-required: merge conflicts"
        return report, outputs
    if not approved and not validate_locale_changes([path for _, path in changes]):
        report["status"] = "review-required: translation changes failed policy"
        return report, outputs
    STATE.write_text(json.dumps({"repository": REPOSITORY, "version": version, "commit": target}, indent=2) + "\n", encoding="utf-8")
    git("add", "--", str(STATE))
    names = git("diff", "--cached", "--name-only", "-z").stdout.decode().split("\0")
    if any(name and name != STATE.as_posix() and not name.startswith(f"{SUBTREE}/") for name in names):
        raise ValueError("Candidate modifies files outside the upstream subtree")
    candidate = git("diff", "--cached", "--binary", "--full-index").stdout
    (output / "candidate.patch").write_bytes(candidate)
    outputs.update(ready="true", patch_sha=hashlib.sha256(candidate).hexdigest())
    report["status"] = "candidate-ready"
    report["manual_review_approved"] = approved
    return report, outputs


def main():
    global REPOSITORY, REMOTE, STATE, LOCALE, SUBTREE
    parser = argparse.ArgumentParser()
    parser.add_argument("--component", choices=("rustyfiles", "argus"), default="rustyfiles")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--approved-commit", default="")
    args = parser.parse_args()
    if args.component == "argus":
        REPOSITORY = "Ray-lea/Argus"
        REMOTE = f"https://github.com/{REPOSITORY}.git"
        STATE = Path("packaging/argus-upstream.json")
        LOCALE = re.compile(r"locales/[A-Za-z][A-Za-z0-9-]*/[A-Za-z][A-Za-z0-9-]*\.json")
        SUBTREE = "argus"
        # any privileged or executable change requires separate human integration
        args.approved_commit = ""
    report, outputs = prepare(args)
    (args.output / "report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps({key: value for key, value in report.items() if key != "changed_files"}, indent=2))
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as stream:
            for key, value in outputs.items():
                stream.write(f"{key}={value}\n")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as stream:
            stream.write(f"## {SUBTREE} upstream\n- Version: {report['release']}\n- Commit: {report['commit']}\n- Status: {report['status']}\n- Changed files: {len(report.get('changed_files', []))}\n")


if __name__ == "__main__":
    main()
