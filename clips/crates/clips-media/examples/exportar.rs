//! prueba todas las formas de exportar y de ver un clip (`exportar <clip.mp4> <carpeta>`)

use clips_core::SECOND;
use clips_media::export::{Order, Progress, export};
use clips_media::play::Player;
use clips_media::read::{VideoReader, movie};

fn main() {
    let mut args = std::env::args().skip(1).map(std::path::PathBuf::from);
    let (source, folder) = (args.next().unwrap(), args.next().unwrap());
    let base = Order { from: SECOND * 35 / 10, until: 13 * SECOND, volumes: None, exact: false, most: None };
    let cases = [
        ("copia", base.clone()),
        ("volumen", Order { volumes: Some(vec![(2, 1.0), (3, 0.25)]), ..base.clone() }),
        ("exacto", Order { exact: true, ..base.clone() }),
        ("chico", Order { most: Some(3 * 1024 * 1024), ..base }),
    ];
    for (name, order) in cases {
        let begin = clips_media::now();
        let result = export(&source, &folder.join(format!("{name}.mp4")), &order, &Progress::default());
        println!("{name}: {result:?} en {} ms", (clips_media::now() - begin) / 10_000);
    }
    let movie = movie(&source).unwrap();
    let mut reader = VideoReader::open(&source, (320, 180)).unwrap();
    let begin = clips_media::now();
    for at in [0, 5, 10, 14] {
        let picture = reader.at(at * SECOND).unwrap().unwrap();
        println!("miniatura {at} s sale en {:.3} s {}x{} brillo {}", picture.at as f64 / SECOND as f64, picture.width, picture.height, picture.pixels.iter().map(|v| u64::from(*v)).sum::<u64>() / picture.pixels.len() as u64);
    }
    println!("miniaturas en {} ms", (clips_media::now() - begin) / 10_000);
    let player = Player::open(&source, &movie, (960, 540));
    player.set_volume(0.0);
    player.seek(4 * SECOND);
    player.play(true);
    let (mut seen, mut last, mut worst) = (0, 0, 0);
    let begin = clips_media::now();
    while clips_media::now() - begin < 3 * SECOND {
        if let Some(picture) = player.picture()
            && picture.at != last
        {
            last = picture.at;
            seen += 1;
            if seen > 5 {
                worst = worst.max((player.state().at - picture.at).abs());
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    println!("reproductor: {seen} imagenes en 3 s y desfase maximo {} ms {:?} {:?}", worst / 10_000, player.state(), player.trouble());
}
