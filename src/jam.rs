//! Membaca jam buka format OpenStreetMap, misalnya "Mo-Fr 08:00-17:00; Sa off".
//! Hanya bentuk umum. Yang lain dianggap tidak diketahui daripada salah.

const HARI: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const MINGGU: i32 = 7 * 1440;
/// Penanda buka 24 jam, dikenali dari awal yang negatif.
const SELALU: (i32, i32) = (-MINGGU, 2 * MINGGU);

/// Hasilnya pasangan buka dan tutup, dalam menit sejak Senin 00.00.
pub fn baca(teks: &str) -> Option<Vec<(i32, i32)>> {
    if teks.trim() == "24/7" {
        return Some(vec![SELALU]);
    }
    let mut per_hari: [Vec<(i32, i32)>; 7] = Default::default();
    let teks = teks.replace(", ", ",");
    for aturan in teks.split(';').map(str::trim).filter(|a| !a.is_empty()) {
        let (hari, waktu) = match aturan.find(' ') {
            Some(i) if aturan.starts_with(char::is_alphabetic) && !aturan.starts_with("sun") => (&aturan[..i], aturan[i..].trim()),
            _ => ("Mo-Su", aturan),
        };
        // Hari libur nasional tidak dihitung.
        if hari == "PH" || hari == "SH" {
            continue;
        }
        let jam: Vec<(i32, i32)> = match waktu {
            "off" | "closed" => vec![],
            "24/7" => vec![(0, 1440)],
            w => w.split(',').map(|r| rentang(r.trim())).collect::<Option<_>>()?,
        };
        for h in daftar_hari(hari)? {
            per_hari[h] = jam.clone();
        }
    }
    if per_hari.iter().all(|j| j == &[(0, 1440)]) {
        return Some(vec![SELALU]);
    }
    let hasil = per_hari.iter().enumerate().flat_map(|(h, j)| j.iter().map(move |(b, t)| (b + h as i32 * 1440, t + h as i32 * 1440)));
    Some(hasil.collect())
}

fn daftar_hari(teks: &str) -> Option<Vec<usize>> {
    let cari = |s: &str| HARI.iter().position(|h| *h == s);
    let mut hasil = Vec::new();
    for bagian in teks.split(',').filter(|b| *b != "PH" && *b != "SH") {
        match bagian.split_once('-') {
            None => hasil.push(cari(bagian)?),
            Some((a, b)) => {
                let (a, b) = (cari(a)?, cari(b)?);
                hasil.extend((0..=(b + 7 - a) % 7).map(|i| (a + i) % 7));
            }
        }
    }
    Some(hasil)
}

fn rentang(teks: &str) -> Option<(i32, i32)> {
    let (a, b) = teks.split_once('-')?;
    let titik = |s: &str| match s.trim() {
        // Di Jawa waktunya hampir sama sepanjang tahun.
        "sunrise" => Some(330),
        "sunset" => Some(1065),
        s => crate::data::menit(s),
    };
    let (buka, mut tutup) = (titik(a)?, titik(b)?);
    if tutup <= buka {
        tutup += 1440;
    }
    Some((buka, tutup))
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn bentuk_umum() {
        assert_eq!(baca("24/7"), Some(vec![SELALU]));
        assert_eq!(baca("Mo-Su 00:00-24:00"), Some(vec![SELALU]));
        assert_eq!(baca("Tu 8:00-12:00,13:00-17:00"), Some(vec![(1920, 2160), (2220, 2460)]));
        let j = baca("Mo-Fr 10:00-21:00; Sa,Su 08:00-21:00; We off; PH off").unwrap();
        assert_eq!(j.len(), 6);
        assert!(!j.iter().any(|(b, _)| (2 * 1440..3 * 1440).contains(b)));
        assert_eq!(baca("Tu-Th, Sa-Su 08:00-15:30; Fr 08:00-14:00").unwrap().len(), 6);
        assert_eq!(baca("17:00-02:00").unwrap()[0], (1020, 1560));
        assert_eq!(baca("Sa-Mo 09:00-10:00").unwrap().len(), 3);
        assert_eq!(baca("sunrise-sunset").unwrap().len(), 7);
    }

    #[test]
    fn bentuk_asing_dianggap_tidak_diketahui() {
        for t in ["", "ngawur", "Mo-Fr 17:00+", "Jan-Mar 08:00-10:00", "Mo[1] 09:00-10:00", "Mo-Fr 08:00-17:00, Sa 09:00-12:00"] {
            assert!(baca(t).is_none_or(|j| j.is_empty()), "{t}");
        }
    }
}
