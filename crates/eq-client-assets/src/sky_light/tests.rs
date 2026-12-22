use super::*;
use std::path::PathBuf;

struct Install(PathBuf);

impl Install {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sky-light-{label}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("resources/SKY")).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        std::fs::write(self.0.join("resources/SKY").join(name), bytes).unwrap();
    }

    /// A made-up map: its last column's first rows, everything else white.
    fn picture(&self, name: &str, side: u32, rows: [[u8; 3]; 4]) {
        let mut bytes = b"DDS ".to_vec();
        let mut header = [0_u32; 31];
        header[0] = 124;
        header[1] = 0x1007;
        (header[2], header[3]) = (side, side);
        header[18] = 32;
        header[19] = 0x40;
        header[21] = 32;
        (header[22], header[23], header[24]) = (0x00ff_0000, 0x0000_ff00, 0x0000_00ff);
        bytes.extend(header.iter().flat_map(|word| word.to_le_bytes()));
        for y in 0..side as usize {
            for x in 0..side as usize {
                let last = x + 1 == side as usize;
                let [red, green, blue] = match rows.get(y) {
                    Some(row) if last => *row,
                    _ => [255; 3],
                };
                bytes.extend([blue, green, red, 255]);
            }
        }
        self.write(name, bytes);
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const WEATHER: &str = "\
[WeatherPattern-Ash]
ColorSet=Ashen
[WeatherPattern-Fair]
ColorSet=Fine
[ColorSet-Ashen]
ColorMap1=Night
Time1=0.75
Transition1=0.1
ColorMap2=Day
Time2=0.25
Transition2=0.1
ColorMap3=Lost
Time3=0.5
[ColorSet-Fine]
ColorMap1=Day
Time1=0
[ColorMap-Night]
File=AshNight
[ColorMap-Day]
File=AshDay
[ColorMap-Lost]
File=Nowhere
";

fn installed(label: &str) -> Install {
    let install = Install::new(label);
    install.write(
        "Sky.ini",
        "[SkySetting-default]\nDefaultWeather=Fair\n[SkySetting-crater]\nDefaultWeather=Ash\n",
    );
    install.write("weather.ini", WEATHER);
    install.picture(
        "ColorMap-AshNight.dds",
        32,
        [[1; 3], [2; 3], [3; 3], [0, 0, 100]],
    );
    install.picture(
        "ColorMap-AshDay.dds",
        32,
        [[11; 3], [12; 3], [13; 3], [200, 100, 0]],
    );
    install
}

fn bytes(rgb: [f32; 3]) -> [f32; 3] {
    rgb.map(|channel| (channel * 255.0 * 10.0).round() / 10.0)
}

#[test]
fn a_zone_s_sky_gives_the_day_its_colours_and_blends_them_as_they_change() {
    let install = installed("day");
    let sky = sky_light(&install.0, "Crater").unwrap();
    // The map that isn't there is passed over; the others are by their time.
    assert_eq!(sky.maps.len(), 2);
    let noon = sky.at(12 * 60);
    assert_eq!(bytes(noon.ambient), [200.0, 100.0, 0.0]);
    assert_eq!((bytes(noon.sun), bytes(noon.moon)), ([11.0; 3], [12.0; 3]));
    assert_eq!(noon.fog.map(bytes), Some([13.0; 3]));
    // Before the first of the day the last still holds.
    for minute in [0, 5 * 60, 23 * 60] {
        assert_eq!(bytes(sky.at(minute).ambient), [0.0, 0.0, 100.0]);
    }
    // Half through a change: 0.05 of a day past 6 AM.
    assert_eq!(bytes(sky.at(6 * 60 + 72).ambient), [100.0, 50.0, 50.0]);
    assert_eq!(bytes(sky.at(6 * 60).ambient), [0.0, 0.0, 100.0]);
    assert_eq!(sky.at(24 * 60 + 5), sky.at(5));
    // Any other zone has the default sky.
    let fair = sky_light(&install.0, "meadow").unwrap();
    assert_eq!(bytes(fair.at(0).ambient), [200.0, 100.0, 0.0]);
}

#[test]
fn a_sky_that_cannot_be_read_gives_no_colours() {
    let install = installed("unread");
    assert!(sky_light(&install.0.join("nowhere"), "crater").is_none());
    // A map of another size is refused.
    install.picture("ColorMap-AshDay.dds", 16, [[9; 3]; 4]);
    assert!(sky_light(&install.0, "meadow").is_none());
    assert_eq!(sky_light(&install.0, "crater").unwrap().maps.len(), 1);
    install.write("weather.ini", "");
    assert!(sky_light(&install.0, "crater").is_none());
}
