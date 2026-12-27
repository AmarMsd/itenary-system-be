use crate::{data, rencana, tanya};

const RABU: u32 = 3;
const SENIN: u32 = 1;

fn buat(teks: &str, jam: &str, hari: u32, lewati: &[&str]) -> rencana::Rencana {
    let tempat = data::muat();
    let m = tanya::baca(teks, &tempat);
    let (nama, t) = m.asal.clone().unwrap_or(("Malioboro".into(), (-7.79325, 110.36578)));
    let asal = rencana::Asal { nama, lat: t.0, lng: t.1, dari_gps: false };
    let lewati: Vec<String> = lewati.iter().map(|s| s.to_string()).collect();
    rencana::susun(asal, data::menit(jam).unwrap(), hari, &m, &lewati, &tempat)
}

fn id(r: &rencana::Rencana) -> Vec<&str> {
    r.perhentian.iter().map(|p| p.id.as_str()).collect()
}

#[test]
fn data_valid() {
    let t = data::muat();
    let mut ids: Vec<_> = t.iter().map(|x| &x.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), t.len());
    for x in &t {
        assert!(data::menit(&x.buka).is_some() && data::menit(&x.tutup).is_some(), "{}", x.id);
        assert!(rencana::dalam_jangkauan((x.lat, x.lng)), "{}", x.id);
    }
}

#[test]
fn membaca_posisi_dan_tujuan() {
    let t = data::muat();
    let m = tanya::baca("Saya lagi di Malioboro, saya harus kemana dulu?", &t);
    assert_eq!(m.asal.unwrap().0, "Malioboro");
    assert!(m.tujuan.is_empty() && m.minat.is_empty());

    let m = tanya::baca("saya di stasiun tugu mau ke candi prambanan", &t);
    assert_eq!(m.asal.unwrap().0, "Stasiun Tugu");
    assert_eq!(m.tujuan, ["prambanan"]);
    assert!(m.minat.is_empty());

    let m = tanya::baca("lagi di prambanan, mau makan sate", &t);
    assert_eq!(m.asal.unwrap().0, "Candi Prambanan");
    assert_eq!(m.minat, ["sate"]);

    assert_eq!(tanya::baca("selain keraton", &t).hindari, ["keraton"]);
}

#[test]
fn durasi_bukan_jam() {
    let t = data::muat();
    assert_eq!(tanya::baca("cuma punya 3 jam", &t).batas_menit, Some(180));
    assert_eq!(tanya::baca("berangkat jam 3", &t).batas_menit, None);
}

#[test]
fn jam_buka_lewat_tengah_malam() {
    let t = data::muat();
    let pawon = t.iter().find(|x| x.id == "gudeg-pawon").unwrap();
    assert!(pawon.buka_selama(1320, 1380, RABU).is_some());
    assert!(pawon.buka_selama(10, 50, RABU).is_some());
    assert!(pawon.buka_selama(1450, 1490, RABU).is_some());
    assert!(pawon.buka_selama(720, 760, RABU).is_none());
}

#[test]
fn hari_libur_dihormati() {
    for jam in ["08:00", "09:00", "11:00"] {
        assert!(!id(&buat("saya di malioboro mau ke keraton", jam, SENIN, &[])).contains(&"keraton"));
    }
    let r = buat("saya di malioboro mau ke keraton", "09:00", SENIN, &[]);
    assert!(r.peringatan.iter().any(|p| p.contains("Keraton")));
}

#[test]
fn rencana_selalu_masuk_akal() {
    let tanya = ["", "mau makan", "ke pantai", "candi", "ngopi", "yang dekat", "cuma 3 jam", "sunset", "ke borobudur", "ke pantai lihat sunset terus makan sate", "museum terus kopi terus makan"];
    let tempat = data::muat();
    for teks in tanya {
        for j in 0..24 {
            for hari in 1..=7 {
                let r = buat(teks, &format!("{j:02}:00"), hari, &[]);
                let mut unik = id(&r);
                unik.sort();
                unik.dedup();
                assert_eq!(unik.len(), r.perhentian.len());
                assert!(r.perhentian.len() <= 6);
                let mut waktu = j * 60;
                for p in &r.perhentian {
                    let t = tempat.iter().find(|t| t.id == p.id).unwrap();
                    waktu += p.tunggu + p.menit;
                    assert!(t.buka_selama(waktu, waktu + p.durasi, hari).is_some(), "{teks} {j} {}", p.id);
                    waktu += p.durasi;
                }
                if teks == "cuma 3 jam" {
                    assert!(waktu - j * 60 <= 180);
                }
            }
        }
    }
}

#[test]
fn keinginan_dipenuhi_dan_lewati_bekerja() {
    let r = buat("mau ke pantai", "13:00", RABU, &[]);
    assert!(r.perhentian.iter().any(|p| p.nama.contains("Pantai")), "{:?}", id(&r));
    let r = buat("lapar", "12:00", RABU, &[]);
    assert_eq!(r.perhentian[0].jenis, data::Jenis::Makan);
    let pertama = r.perhentian[0].id.clone();
    assert!(!id(&buat("lapar", "12:00", RABU, &[&pertama])).contains(&pertama.as_str()));
}

#[test]
fn pantai_saat_senja_jadi_satu_tempat() {
    let r = buat("mau ke pantai lihat sunset terus makan sate", "13:00", RABU, &[]);
    let p = r.perhentian.iter().find(|p| p.nama.contains("Pantai")).expect("ada pantai");
    assert!(p.tiba.as_str() >= "16.00" && p.tiba.as_str() <= "17.50", "{}", p.tiba);
    assert!(r.perhentian.iter().any(|p| p.id == "pak-pong"));
    assert!(r.peringatan.is_empty(), "{:?}", r.peringatan);
}

#[test]
fn pantai_senja_dari_jam_berapa_pun() {
    for jam in 6..=16 {
        for hari in 1..=7 {
            let r = buat("mau ke pantai lihat sunset", &format!("{jam:02}:00"), hari, &[]);
            let ada = r.perhentian.iter().any(|p| {
                ["parangtritis", "gumuk-pasir"].contains(&p.id.as_str()) && p.tiba.as_str() >= "16.00" && p.tiba.as_str() <= "17.50"
            });
            let tunggu = r.perhentian.iter().map(|p| p.tunggu).max().unwrap();
            assert!(tunggu <= 150, "{jam} hari {hari}: menunggu {tunggu} menit");
            assert!(ada, "{jam} hari {hari}: {:?}", r.perhentian.iter().map(|p| (&p.id, &p.tiba)).collect::<Vec<_>>());
        }
    }
}

#[test]
fn contoh_rencana() {
    for (teks, jam) in [
        ("saya lagi di malioboro, saya harus kemana dulu", "09:00"),
        ("saya lagi di malioboro, saya harus kemana dulu", "13:00"),
        ("saya lagi di malioboro, saya harus kemana dulu", "19:00"),
        ("saya lagi di malioboro, saya harus kemana dulu", "23:30"),
        ("mau ke pantai lihat sunset terus makan sate", "13:00"),
        ("mau ke pantai lihat sunset", "08:00"),
        ("mau ke pantai lihat sunset", "14:00"),
        ("mau ke pantai lihat sunset", "19:00"),
        ("di tugu, cuma punya 3 jam", "10:00"),
        ("ke borobudur", "08:00"),
    ] {
        let r = buat(teks, jam, RABU, &[]);
        println!("\n{jam} {teks}  [{} km, selesai {}] {:?}", r.total_km, r.selesai, r.peringatan);
        for p in &r.perhentian {
            println!("  {}-{} {} | {} km {} | {}", p.tiba, p.berangkat, p.nama, p.km, p.arah, p.alasan);
        }
    }
}

#[test]
fn hari_berangkat_dibaca() {
    for (teks, hari, geser) in [
        ("besok jam 9 ke mana", SENIN, 1),
        ("lusa mau ke pantai", SENIN, 2),
        ("hari Minggu enaknya kemana", RABU, 4),
        ("besok minggu ke pantai", 6, 1),
        ("rabu", RABU, 0),
        ("minggu ini capek, ke mana ya", SENIN, 0),
        ("ke mana dulu", SENIN, 0),
    ] {
        assert_eq!(tanya::geser_hari(teks, hari), geser, "{teks}");
    }
}

#[test]
fn urutan_yang_disebut_diikuti() {
    let posisi = |r: &rencana::Rencana, cocok: &dyn Fn(&rencana::Perhentian) -> bool| r.perhentian.iter().position(cocok);
    let sate = |p: &rencana::Perhentian| p.id == "pak-pong";
    let pantai = |p: &rencana::Perhentian| p.nama.contains("Pantai") || p.id == "gumuk-pasir";
    for jam in 8..=15 {
        for hari in 1..=7 {
            let j = format!("{jam:02}:00");
            let r = buat("mau ke pantai lihat sunset terus makan sate", &j, hari, &[]);
            let (p, s) = (posisi(&r, &pantai), posisi(&r, &sate));
            assert!(p.is_some() && s.is_some() && p < s, "{jam} hari {hari}: {:?} {:?}", id(&r), r.peringatan);
            assert!(r.perhentian[p.unwrap()].tiba.as_str() >= "16.00", "{jam} hari {hari}");
        }
    }
    let r = buat("di malioboro mau ke prambanan terus ke keraton", "08:00", RABU, &[]);
    assert_eq!(id(&r)[..2], ["prambanan", "keraton"]);
    let r = buat("di malioboro mau ke keraton terus ke prambanan", "09:00", RABU, &[]);
    assert_eq!(id(&r)[..2], ["keraton", "prambanan"]);
}

#[test]
fn urutan_yang_mustahil_diubah_atau_dilanjutkan() {
    // Keraton sudah tutup setelah Prambanan, jadi urutannya dibalik dan diberi tahu.
    let r = buat("di malioboro mau ke prambanan terus ke keraton", "11:30", RABU, &[]);
    assert_eq!(id(&r)[..2], ["keraton", "prambanan"]);
    assert!(r.peringatan[0].contains("Urutannya diubah"), "{:?}", r.peringatan);
    // Keraton libur, tetapi tujuan berikutnya tetap didatangi.
    let r = buat("di malioboro mau ke keraton terus ke prambanan", "09:00", SENIN, &[]);
    assert_eq!(id(&r)[0], "prambanan");
    assert!(r.peringatan.iter().any(|p| p.contains("Keraton")) && !r.peringatan.iter().any(|p| p.contains("Urutannya")));
}

#[test]
fn rute_lambat_tidak_membuat_tempat_keburu_tutup() {
    let tempat = data::muat();
    let mut sempat_salah = 0;
    for teks in ["", "ke prambanan", "sarapan soto terus ke prambanan"] {
        for jam in 7..=15 {
            let susun = |lambat| {
                let mut m = tanya::baca(teks, &tempat);
                m.lambat = lambat;
                let asal = rencana::Asal { nama: "Malioboro".into(), lat: -7.79325, lng: 110.36578, dari_gps: false };
                let mut r = rencana::susun(asal, jam * 60, RABU, &m, &[], &tempat);
                // Jalanan sebenarnya 90% lebih lama dari perkiraan.
                let ruas: Vec<_> = r.perhentian.iter().map(|p| (p.km, (p.menit as f64 / (1.0 + lambat) * 1.9) as i32)).collect();
                r.pakai_rute(&ruas, vec![], jam * 60, RABU, &tempat).len()
            };
            sempat_salah += susun(0.0);
            assert_eq!(susun(0.95), 0, "{teks} jam {jam}");
        }
    }
    assert!(sempat_salah > 0, "tes ini harus memuat kasus yang bermasalah");
}

#[test]
fn lama_perjalanan_dibaca() {
    for (teks, n) in [("3 hari di jogja", 3), ("dua hari ke bandung", 2), ("2 hari 1 malam", 2), ("3 malam", 4), ("berangkat 3 hari lagi", 1), ("cuma 3 jam", 1), ("", 1), ("30 hari", 5)] {
        assert_eq!(tanya::jumlah_hari(teks), n, "{teks}");
    }
}

#[test]
fn susun_ulang_hanya_mengubah_urutan_bila_perlu() {
    use crate::rencana::{Sisa, jadwal_sisa, urutkan_sisa};
    let s = |id: &str, lng: f64, tutup: Option<i32>| Sisa { id: id.into(), lat: -7.8, lng, durasi: 60, buka: tutup.map(|_| 480), tutup };
    let dari = (-7.8, 110.36);
    // Semua masih sempat, jadi urutannya tetap.
    let santai = [s("a", 110.40, None), s("b", 110.37, None), s("c", 110.38, Some(1200))];
    assert_eq!(urutkan_sisa(dari, 600, &santai), [0, 1, 2]);
    // "c" keburu tutup bila didatangi terakhir.
    let telat = [s("a", 110.40, None), s("b", 110.37, None), s("c", 110.38, Some(700))];
    let u = urutkan_sisa(dari, 600, &telat);
    assert_eq!(u[0], 2, "{u:?}");
    let j = jadwal_sisa(600, &[&telat[2], &telat[0]], &[(1.0, 10), (2.0, 20)]);
    assert_eq!((j[0].tiba.as_str(), j[1].tiba.as_str(), j[0].sempat), ("10.10", "11.30", true));
    assert!(!jadwal_sisa(695, &[&telat[2]], &[(1.0, 10)])[0].sempat);
    assert!(urutkan_sisa(dari, 600, &[]).is_empty());
}
