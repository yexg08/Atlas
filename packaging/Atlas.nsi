Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
Name "Atlas ${ATLAS_VERSION}"
OutFile "${ATLAS_OUTPUT}"
InstallDir "$PROGRAMFILES64\Atlas"
VIProductVersion "${ATLAS_VERSION}.0"
VIAddVersionKey "ProductName" "Atlas"
VIAddVersionKey "FileDescription" "Atlas Setup"
VIAddVersionKey "CompanyName" "Atlas contributors"
VIAddVersionKey "LegalCopyright" "Atlas contributors and upstream authors"
VIAddVersionKey "FileVersion" "${ATLAS_VERSION}"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!include "WordFunc.nsh"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Atlas"
Var OldDirectory
Var OldVersion
Var NewDirectory
Var NewCreated
Var RefreshStarted
Var RegistrationStarted
Var RebindStarted
Var PreviousBackup
Var PreviousBackupVersion

!define MUI_ICON "${__FILEDIR__}\..\branding\atlas.ico"
!define MUI_UNICON "${__FILEDIR__}\..\branding\atlas.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${ATLAS_BUNDLE}\LICENSE-Argus.txt"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "English"

!macro RemoveKnownFiles DIR
    Delete "${DIR}\atlas.exe"
    Delete "${DIR}\argus.exe"
    Delete "${DIR}\rustyfiles.exe"
    Delete "${DIR}\directlook.exe"
    Delete "${DIR}\rustyfiles-elevated.exe"
    Delete "${DIR}\rustyfiles-shellguard.exe"
    Delete "${DIR}\rustyfiles-launcher.exe"
    Delete "${DIR}\rustyfiles-open.exe"
    Delete /REBOOTOK "${DIR}\rustyfiles_dialog.dll"
    Delete "${DIR}\atlas-clips.exe"
    Delete "${DIR}\atlas-clips-recorder.exe"
    Delete /REBOOTOK "${DIR}\atlas-update.exe"
    Delete /REBOOTOK "${DIR}\atlas-updater.exe"
    Delete "${DIR}\LICENSE-Argus.txt"
    Delete "${DIR}\LICENSE-RustyFiles.txt"
    Delete "${DIR}\LICENSE-Spotifast.txt"
    Delete "${DIR}\THIRD-PARTY-NOTICES.txt"
    Delete "${DIR}\README.md"
    Delete "${DIR}\SHA256.json"
    Delete "${DIR}\release-public.key"
    Delete "${DIR}\atlas-version.txt"
    Delete "${DIR}\atlas-maintenance.ps1"
    Delete "${DIR}\atlas-integrations.ps1"
    Delete "${DIR}\atlas-check-updates.ps1"
    Delete "${DIR}\atlas-update-dispatch.ps1"
    Delete "${DIR}\atlas-recovery.ps1"
    Delete "${DIR}\uninstall.exe"
    RMDir /REBOOTOK "${DIR}"
!macroend

!macro RegisterAtlas DIR VERSION
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "Atlas"
    WriteRegExpandStr HKLM "SYSTEM\CurrentControlSet\Services\EventLog\Application\Atlas Privileged" "EventMessageFile" "%SystemRoot%\System32\EventCreate.exe"
    WriteRegDWORD HKLM "SYSTEM\CurrentControlSet\Services\EventLog\Application\Atlas Privileged" "TypesSupported" 7
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Atlas contributors"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "MainBinaryName" "argus.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "${DIR}\atlas.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '$\"${DIR}\uninstall.exe$\"'
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    CreateDirectory "$SMPROGRAMS\Atlas"
    CreateShortCut "$SMPROGRAMS\Atlas\Atlas.lnk" "${DIR}\atlas.exe"
    CreateShortCut "$SMPROGRAMS\Atlas\Atlas Files.lnk" "${DIR}\rustyfiles.exe"
    CreateShortCut "$SMPROGRAMS\Atlas\Atlas Task Manager.lnk" "${DIR}\argus.exe"
    ; una version anterior recuperada puede no tener Atlas Clips
    ${If} ${FileExists} "${DIR}\atlas-clips.exe"
        CreateShortCut "$SMPROGRAMS\Atlas\Atlas Clips.lnk" "${DIR}\atlas-clips.exe"
    ${Else}
        Delete "$SMPROGRAMS\Atlas\Atlas Clips.lnk"
    ${EndIf}
    ${If} "${VERSION}" == "0.1.0"
        CreateShortCut "$SMPROGRAMS\Atlas\Buscar actualizaciones.lnk" "$WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" '-NoProfile -ExecutionPolicy RemoteSigned -File "${DIR}\atlas-check-updates.ps1"'
    ${Else}
        CreateShortCut "$SMPROGRAMS\Atlas\Buscar actualizaciones.lnk" "$WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" '-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "${DIR}\atlas-check-updates.ps1"'
    ${EndIf}
    CreateShortCut "$DESKTOP\Atlas.lnk" "${DIR}\atlas.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "${DIR}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
!macroend

!macro AcquireInstallerMutex
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Global\AtlasInstallerMaintenance") p.r0 ?e'
    Pop $1
    ${If} $0 == 0
    ${OrIf} $1 == 183
        MessageBox MB_ICONSTOP "Ya hay una instalacion o desinstalacion de Atlas en curso."
        SetErrorLevel 1
        Abort
    ${EndIf}
!macroend

Function .onInit
    !insertmacro AcquireInstallerMutex
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "Atlas requiere Windows de 64 bits."
        Abort
    ${EndIf}
    SetRegView 64
    SetShellVarContext all
    StrCpy $INSTDIR "$PROGRAMFILES64\Atlas"
    StrCpy $NewDirectory "$INSTDIR\app-${ATLAS_VERSION}"
    StrCpy $NewCreated 0
    StrCpy $RefreshStarted 0
    StrCpy $RegistrationStarted 0
    StrCpy $RebindStarted 0
    ReadRegStr $OldDirectory HKLM "${UNINSTALL_KEY}" "InstallLocation"
    ReadRegStr $OldVersion HKLM "${UNINSTALL_KEY}" "DisplayVersion"
    ReadRegStr $PreviousBackup HKLM "${UNINSTALL_KEY}" "PreviousInstallLocation"
    ReadRegStr $PreviousBackupVersion HKLM "${UNINSTALL_KEY}" "PreviousDisplayVersion"
    System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i.r0'
    ${If} $0 != -1
        IntOp $1 $0 & 0x400
        ${If} $1 != 0
            MessageBox MB_ICONSTOP "La carpeta de Atlas es un enlace. No se puede instalar ahi."
            Abort
        ${EndIf}
        ${If} $OldDirectory == ""
            MessageBox MB_ICONSTOP "Existe una carpeta Atlas sin registro de instalacion. Cambie su nombre antes de continuar."
            Abort
        ${EndIf}
        ${If} $OldDirectory != "$INSTDIR\app-$OldVersion"
            MessageBox MB_ICONSTOP "La ruta registrada de Atlas es inesperada."
            Abort
        ${EndIf}
        ${VersionCompare} "${ATLAS_VERSION}" "$OldVersion" $0
        ${If} $0 != 1
            MessageBox MB_ICONSTOP "Ya hay una version igual o superior de Atlas. Para reinstalar, desinstalela primero."
            Abort
        ${EndIf}
        System::Call 'kernel32::GetFileAttributesW(w "$OldDirectory") i.r0'
        IntOp $1 $0 & 0x400
        ${If} $0 == -1
        ${OrIf} $1 != 0
            MessageBox MB_ICONSTOP "La instalacion anterior no tiene una ruta segura."
            Abort
        ${EndIf}
    ${ElseIf} $OldDirectory != ""
        MessageBox MB_ICONSTOP "El registro de Atlas indica una instalacion ausente."
        Abort
    ${EndIf}
    System::Call 'kernel32::GetFileAttributesW(w "$NewDirectory") i.r0'
    ${If} $0 != -1
        ReadRegStr $1 HKLM "${UNINSTALL_KEY}" "FailedInstallLocation"
        ${If} $1 == $NewDirectory
            IntOp $1 $0 & 0x400
            ${If} $1 == 0
                !insertmacro RemoveKnownFiles "$NewDirectory"
                System::Call 'kernel32::GetFileAttributesW(w "$NewDirectory") i.r0'
            ${EndIf}
        ${EndIf}
    ${EndIf}
    ${If} $0 != -1
        MessageBox MB_ICONSTOP "Ya existe la carpeta de esta version."
        Abort
    ${EndIf}
FunctionEnd

Section "Atlas" SEC_MAIN
    ClearErrors
    CreateDirectory "$INSTDIR"
    IfErrors InstallFailed
    ; reset the parent to Program Files inherited ACLs before creating the new version
    nsExec::ExecToStack '"$SYSDIR\icacls.exe" "$INSTDIR" /setowner *S-1-5-32-544'
    Pop $0
    Pop $1
    ${If} $0 != 0
        Goto InstallFailed
    ${EndIf}
    nsExec::ExecToStack '"$SYSDIR\icacls.exe" "$INSTDIR" /reset'
    Pop $0
    Pop $1
    ${If} $0 != 0
        Goto InstallFailed
    ${EndIf}
    ${If} $OldDirectory != ""
        ClearErrors
        StrCpy $0 1
        ${If} ${Silent}
            ; una actualizacion aceptada por el usuario cierra Task Manager (se vuelve a abrir despues)
            ExecWait '"$OldDirectory\argus.exe" --argus-close-copies'
            nsExec::Exec '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-Process -Name argus -ErrorAction SilentlyContinue | Where-Object { $$_.Path -eq (Join-Path $\'$OldDirectory$\' $\'argus.exe$\') } | Stop-Process -Force"'
            Pop $1
            ClearErrors
        ${EndIf}
        ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "$OldDirectory\atlas-maintenance.ps1" -Mode Check -ApplicationDirectory "$OldDirectory"' $0
        ${If} $0 != 0
        ${OrIf} ${Errors}
            MessageBox MB_ICONSTOP "Cierre Atlas, incluido el Dock, las funciones de escritorio y Atlas Clips, antes de actualizar."
            Abort
        ${EndIf}
    ${EndIf}
    ClearErrors
    CreateDirectory "$NewDirectory"
    IfErrors InstallFailed
    StrCpy $NewCreated 1
    SetOutPath "$NewDirectory"
    File "${ATLAS_BUNDLE}\atlas.exe"
    File "${ATLAS_BUNDLE}\argus.exe"
    File "${ATLAS_BUNDLE}\rustyfiles.exe"
    File "${ATLAS_BUNDLE}\directlook.exe"
    File "${ATLAS_BUNDLE}\rustyfiles-elevated.exe"
    File "${ATLAS_BUNDLE}\rustyfiles-shellguard.exe"
    File "${ATLAS_BUNDLE}\rustyfiles-launcher.exe"
    File "${ATLAS_BUNDLE}\rustyfiles-open.exe"
    File "${ATLAS_BUNDLE}\rustyfiles_dialog.dll"
    File "${ATLAS_BUNDLE}\atlas-clips.exe"
    File "${ATLAS_BUNDLE}\atlas-clips-recorder.exe"
    File "${ATLAS_BUNDLE}\atlas-update.exe"
    File "${ATLAS_BUNDLE}\atlas-updater.exe"
    File "${ATLAS_BUNDLE}\LICENSE-Argus.txt"
    File "${ATLAS_BUNDLE}\LICENSE-RustyFiles.txt"
    File "${ATLAS_BUNDLE}\LICENSE-Spotifast.txt"
    File "${ATLAS_BUNDLE}\THIRD-PARTY-NOTICES.txt"
    File "${ATLAS_BUNDLE}\README.md"
    File "${ATLAS_BUNDLE}\SHA256.json"
    File /oname=release-public.key "${ATLAS_PUBLIC_KEY}"
    File /oname=atlas-version.txt "${ATLAS_VERSION_FILE}"
    File "${__FILEDIR__}\atlas-maintenance.ps1"
    File "${__FILEDIR__}\atlas-integrations.ps1"
    File "${__FILEDIR__}\atlas-check-updates.ps1"
    File "${__FILEDIR__}\atlas-update-dispatch.ps1"
    File "${__FILEDIR__}\atlas-recovery.ps1"
    IfErrors InstallFailed
    WriteUninstaller "$NewDirectory\uninstall.exe"
    IfErrors InstallFailed
    ClearErrors
    StrCpy $0 1
    ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-maintenance.ps1" -Mode Verify -ApplicationDirectory "$NewDirectory"' $0
    ${If} $0 != 0
    ${OrIf} ${Errors}
        Goto InstallFailed
    ${EndIf}

    ${If} $OldDirectory != ""
        StrCpy $RefreshStarted 1
        ClearErrors
        StrCpy $0 1
        ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-maintenance.ps1" -Mode Refresh -ApplicationDirectory "$NewDirectory"' $0
        ${If} $0 != 0
        ${OrIf} ${Errors}
            Goto InstallFailed
        ${EndIf}
        StrCpy $RebindStarted 1
        ClearErrors
        StrCpy $0 1
        ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-maintenance.ps1" -Mode Rebind -ApplicationDirectory "$NewDirectory" -PreviousDirectory "$OldDirectory"' $0
        ${If} $0 != 0
        ${OrIf} ${Errors}
            Goto InstallFailed
        ${EndIf}
    ${EndIf}
    StrCpy $RegistrationStarted 1
    ClearErrors
    !insertmacro RegisterAtlas "$NewDirectory" "${ATLAS_VERSION}"
    IfErrors InstallFailed
    DeleteRegValue HKLM "${UNINSTALL_KEY}" "FailedInstallLocation"
    DeleteRegValue HKLM "${UNINSTALL_KEY}" "FailedDisplayVersion"
    ${If} $OldDirectory != ""
        WriteRegStr HKLM "${UNINSTALL_KEY}" "PreviousInstallLocation" "$OldDirectory"
        WriteRegStr HKLM "${UNINSTALL_KEY}" "PreviousDisplayVersion" "$OldVersion"
        CreateShortCut "$SMPROGRAMS\Atlas\Recuperar version anterior.lnk" "$WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" '-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-recovery.ps1" -Apply'
        ${If} $PreviousBackup != ""
        ${AndIf} $PreviousBackup == "$PROGRAMFILES64\Atlas\app-$PreviousBackupVersion"
        ${AndIf} $PreviousBackup != $OldDirectory
        ${AndIf} $PreviousBackup != $NewDirectory
            System::Call 'kernel32::GetFileAttributesW(w "$PreviousBackup") i.r0'
            IntOp $1 $0 & 0x400
            ${If} $0 != -1
            ${AndIf} $1 == 0
                !insertmacro RemoveKnownFiles "$PreviousBackup"
            ${EndIf}
        ${EndIf}
    ${ElseIfNot} ${Silent}
        ClearErrors
        StrCpy $0 1
        ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-integrations.ps1" -Mode LaunchSetup' $0
        ${If} $0 != 0
        ${OrIf} ${Errors}
            MessageBox MB_ICONEXCLAMATION "Atlas se instalo. Puedes elegir tus aplicaciones predeterminadas desde el centro de Atlas."
        ${EndIf}
    ${EndIf}
    ClearErrors
    StrCpy $0 1
    ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-integrations.ps1" -Mode ConfigureUpdates' $0
    ${If} $0 != 0
    ${OrIf} ${Errors}
        DetailPrint "No se pudo registrar la busqueda automatica de actualizaciones."
        ${IfNot} ${Silent}
            MessageBox MB_ICONEXCLAMATION "Atlas se instalo, pero Windows no pudo configurar la busqueda automatica de actualizaciones. Puedes buscar manualmente desde Atlas."
        ${EndIf}
    ${EndIf}
    Goto InstallDone
    InstallFailed:
        ${If} $RebindStarted == 1
            ClearErrors
            StrCpy $0 1
            ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-maintenance.ps1" -Mode Rebind -ApplicationDirectory "$OldDirectory" -PreviousDirectory "$NewDirectory"' $0
            ${If} $0 != 0
            ${OrIf} ${Errors}
                Goto RollbackFailed
            ${EndIf}
        ${EndIf}
        ${If} $RefreshStarted == 1
            ClearErrors
            StrCpy $0 1
            ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "$OldDirectory\atlas-maintenance.ps1" -Mode Refresh -ApplicationDirectory "$OldDirectory"' $0
            ${If} $0 != 0
            ${OrIf} ${Errors}
                MessageBox MB_ICONSTOP "No se pudo restaurar un componente administrativo. Se conservan ambas versiones para reparacion."
                SetErrorLevel 2
                Abort
            ${EndIf}
        ${EndIf}
        ${If} $RegistrationStarted == 1
            ClearErrors
            ${If} $OldDirectory != ""
                !insertmacro RegisterAtlas "$OldDirectory" "$OldVersion"
                IfErrors RollbackFailed
            ${Else}
                DeleteRegKey HKLM "${UNINSTALL_KEY}"
                Delete "$SMPROGRAMS\Atlas\Atlas.lnk"
                Delete "$SMPROGRAMS\Atlas\Atlas Files.lnk"
                Delete "$SMPROGRAMS\Atlas\Atlas Task Manager.lnk"
    Delete "$SMPROGRAMS\Atlas\Atlas Clips.lnk"
                Delete "$SMPROGRAMS\Atlas\Buscar actualizaciones.lnk"
    Delete "$SMPROGRAMS\Atlas\Recuperar version anterior.lnk"
                Delete "$DESKTOP\Atlas.lnk"
                RMDir "$SMPROGRAMS\Atlas"
            ${EndIf}
        ${EndIf}
        ${If} $NewCreated == 1
            !insertmacro RemoveKnownFiles "$NewDirectory"
        ${EndIf}
        ${If} $OldDirectory == ""
            RMDir "$INSTDIR"
        ${EndIf}
        MessageBox MB_ICONSTOP "No se pudo terminar la instalacion."
        SetErrorLevel 1
        Abort
    RollbackFailed:
        MessageBox MB_ICONSTOP "No se pudo restaurar el registro de Atlas. Se conservan ambas versiones para reparacion."
        SetErrorLevel 2
        Abort
    InstallDone:
SectionEnd

Function un.onInit
    !insertmacro AcquireInstallerMutex
    SetRegView 64
    SetShellVarContext all
    ReadRegStr $NewDirectory HKLM "${UNINSTALL_KEY}" "InstallLocation"
    ReadRegStr $OldVersion HKLM "${UNINSTALL_KEY}" "DisplayVersion"
    ReadRegStr $PreviousBackup HKLM "${UNINSTALL_KEY}" "PreviousInstallLocation"
    ReadRegStr $PreviousBackupVersion HKLM "${UNINSTALL_KEY}" "PreviousDisplayVersion"
    ${If} $NewDirectory != "$PROGRAMFILES64\Atlas\app-$OldVersion"
    ${OrIf} $NewDirectory != $INSTDIR
        MessageBox MB_ICONSTOP "La ruta del desinstalador no coincide con Atlas."
        Abort
    ${EndIf}
    System::Call 'kernel32::GetFileAttributesW(w "$PROGRAMFILES64\Atlas") i.r0'
    IntOp $1 $0 & 0x400
    ${If} $0 == -1
    ${OrIf} $1 != 0
        MessageBox MB_ICONSTOP "Ruta de Atlas insegura."
        Abort
    ${EndIf}
    System::Call 'kernel32::GetFileAttributesW(w "$NewDirectory") i.r0'
    IntOp $1 $0 & 0x400
    ${If} $0 == -1
    ${OrIf} $1 != 0
        MessageBox MB_ICONSTOP "Ruta de Atlas insegura."
        Abort
    ${EndIf}
FunctionEnd

Section "Uninstall"
    ClearErrors
    StrCpy $0 1
    ExecWait '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "$NewDirectory\atlas-maintenance.ps1" -Mode Remove -ApplicationDirectory "$NewDirectory"' $0
    ${If} $0 != 0
    ${OrIf} ${Errors}
        MessageBox MB_ICONSTOP "No se pudo retirar Atlas completamente. Desactive el Dock y las integraciones de Windows, cierre Atlas y Atlas Clips y vuelva a intentarlo."
        SetErrorLevel 1
        Abort
    ${EndIf}
    Delete "$SMPROGRAMS\Atlas\Atlas.lnk"
    Delete "$SMPROGRAMS\Atlas\Atlas Files.lnk"
    Delete "$SMPROGRAMS\Atlas\Atlas Task Manager.lnk"
    Delete "$SMPROGRAMS\Atlas\Atlas Clips.lnk"
    Delete "$SMPROGRAMS\Atlas\Buscar actualizaciones.lnk"
    Delete "$SMPROGRAMS\Atlas\Recuperar version anterior.lnk"
    RMDir "$SMPROGRAMS\Atlas"
    Delete "$DESKTOP\Atlas.lnk"
    ${If} $PreviousBackup != ""
    ${AndIf} $PreviousBackup == "$PROGRAMFILES64\Atlas\app-$PreviousBackupVersion"
    ${AndIf} $PreviousBackup != $NewDirectory
        System::Call 'kernel32::GetFileAttributesW(w "$PreviousBackup") i.r0'
        IntOp $1 $0 & 0x400
        ${If} $0 != -1
        ${AndIf} $1 == 0
            !insertmacro RemoveKnownFiles "$PreviousBackup"
        ${EndIf}
    ${EndIf}
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    !insertmacro RemoveKnownFiles "$NewDirectory"
    RMDir "$PROGRAMFILES64\Atlas"
SectionEnd
