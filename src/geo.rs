//! Perkiraan jarak dan waktu. Dipakai bila rute Geoapify tidak tersedia.

/// Jalan rata-rata lebih panjang daripada garis lurus.
const FAKTOR_JALAN: f64 = 1.35;

pub type Titik = (f64, f64);

pub fn km_lurus(a: Titik, b: Titik) -> f64 {
    let (dlat, dlng) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dlat / 2.0).sin().powi(2)
        + a.0.to_radians().cos() * b.0.to_radians().cos() * (dlng / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().asin()
}

pub fn km_jalan(a: Titik, b: Titik) -> f64 {
    km_lurus(a, b) * FAKTOR_JALAN
}

/// 8 km pertama dianggap lalu lintas kota (22 km/jam), sisanya 42 km/jam, plus 3 menit parkir.
pub fn menit_jalan(km: f64) -> i32 {
    let kota = km.min(8.0);
    (3.0 + kota / 22.0 * 60.0 + (km - kota) / 42.0 * 60.0).round() as i32
}

pub fn derajat(a: Titik, b: Titik) -> f64 {
    let (la, lb, d) = (a.0.to_radians(), b.0.to_radians(), (b.1 - a.1).to_radians());
    let y = d.sin() * lb.cos();
    let x = la.cos() * lb.sin() - la.sin() * lb.cos() * d.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

pub fn arah(derajat: f64) -> &'static str {
    const NAMA: [&str; 8] = ["utara", "timur laut", "timur", "tenggara", "selatan", "barat daya", "barat", "barat laut"];
    NAMA[(derajat / 45.0).round() as usize % 8]
}

/// Selisih waktu setempat dari UTC dalam jam. Batasnya perkiraan dari pembagian provinsi.
fn zona(t: Titik) -> f64 {
    let (lat, lng) = t;
    let wita = lng >= 115.8 || (lat < -7.9 && lng >= 114.43) || ((-4.3..-1.3).contains(&lat) && lng >= 114.6);
    if lng >= 127.0 || (lat < -2.0 && lat > -7.0 && lng >= 125.5) {
        9.0
    } else if wita {
        8.0
    } else {
        7.0
    }
}

/// Jam matahari terbenam setempat, dalam menit sejak tengah malam. Ketelitiannya beberapa menit.
pub fn terbenam(t: Titik, hari_ke: u32) -> i32 {
    let n = hari_ke as f64;
    let deklinasi = (-23.44 * (2.0 * std::f64::consts::PI / 365.0 * (n + 10.0)).cos()).to_radians();
    let b = 2.0 * std::f64::consts::PI / 365.0 * (n - 81.0);
    let koreksi = 9.87 * (2.0 * b).sin() - 7.53 * b.cos() - 1.5 * b.sin();
    let lat = t.0.to_radians();
    let sudut = (((-0.833f64).to_radians().sin() - lat.sin() * deklinasi.sin()) / (lat.cos() * deklinasi.cos())).clamp(-1.0, 1.0);
    (720.0 - 4.0 * (t.1 - 15.0 * zona(t)) - koreksi + 4.0 * sudut.acos().to_degrees()).round() as i32
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn matahari_terbenam_menurut_kota_dan_musim() {
        let dekat = |t: Titik, hari, harap: i32| {
            let hasil = terbenam(t, hari);
            assert!((hasil - harap).abs() <= 6, "{t:?} hari {hari}: {hasil}, harusnya sekitar {harap}");
        };
        dekat((-7.79, 110.37), 362, 17 * 60 + 57);
        dekat((-7.79, 110.37), 172, 17 * 60 + 32);
        dekat((-6.92, 107.61), 362, 18 * 60 + 7);
        dekat((-8.72, 115.17), 362, 18 * 60 + 40);
    }
}
