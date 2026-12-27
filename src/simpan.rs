//! Data pribadi pengguna: tempat tersimpan, perjalanan, foto, setelan, dan riwayat.
//! Disimpan di Supabase, atau di file bila Supabase tidak diatur.
use crate::aktivitas::{Aktivitas, Catatan};
use crate::data::Jenis;
use crate::geo::km_lurus;
use crate::supabase::Supabase;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAKS_TEMPAT: usize = 1000;
const MAKS_PERJALANAN: usize = 300;
const MAKS_FOTO: usize = 60;
const MAKS_ALBUM: usize = 2000;
/// Nama yang sama lebih jauh dari ini dianggap tempat lain, misalnya Alun-Alun di dua kota.
const KM_SELOKASI: f64 = 1.0;
pub const MAKS_UKURAN_FOTO: usize = 3 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusTempat {
    Ingin,
    Pernah,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TempatSimpan {
    pub id: String,
    pub nama: String,
    pub jenis: Jenis,
    pub lat: f64,
    pub lng: f64,
    #[serde(default)]
    pub catatan: String,
    pub status: StatusTempat,
    /// 1 sampai 5, atau 0 bila belum dinilai.
    #[serde(default)]
    pub nilai: u8,
    /// Catatan pribadi.
    #[serde(default)]
    pub pribadi: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TitikNama {
    pub nama: String,
    pub lat: f64,
    pub lng: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Henti {
    pub id: String,
    pub nama: String,
    pub jenis: Jenis,
    #[serde(default)]
    pub catatan: String,
    pub lat: f64,
    pub lng: f64,
    pub km: f64,
    pub menit: i32,
    pub durasi: i32,
    pub tiba: String,
    pub berangkat: String,
    #[serde(default)]
    pub buka_menit: Option<i32>,
    #[serde(default)]
    pub tutup_menit: Option<i32>,
    #[serde(default)]
    pub tujuan_maps: Option<String>,
    /// Jam sampai yang sebenarnya, "HH.MM".
    #[serde(default)]
    pub sampai: Option<String>,
    #[serde(default)]
    pub dilewati: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HariJalan {
    /// YYYY-MM-DD
    pub tanggal: String,
    pub asal: TitikNama,
    #[serde(default)]
    pub pulang: Option<TitikNama>,
    #[serde(default)]
    pub mulai: String,
    #[serde(default)]
    pub total_km: f64,
    pub perhentian: Vec<Henti>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JenisBiaya {
    Bensin,
    Tol,
    Parkir,
    Tiket,
    Makan,
    Penginapan,
    Lainnya,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Biaya {
    pub id: String,
    pub jenis: JenisBiaya,
    #[serde(default)]
    pub keterangan: String,
    /// Rupiah
    pub jumlah: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusJalan {
    #[default]
    Rencana,
    Jalan,
    Selesai,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Perjalanan {
    /// Diisi server.
    #[serde(default)]
    pub id: String,
    pub nama: String,
    #[serde(default)]
    pub status: StatusJalan,
    #[serde(default)]
    pub cerita: String,
    pub hari: Vec<HariJalan>,
    #[serde(default)]
    pub biaya: Vec<Biaya>,
    #[serde(default = "satu")]
    pub orang: u32,
    /// Id foto, hanya diubah lewat unggah dan hapus foto.
    #[serde(default)]
    pub foto: Vec<String>,
    /// Kode tautan publik, hanya diubah lewat tombol bagikan.
    #[serde(default)]
    pub bagikan: Option<String>,
}

fn satu() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Setelan {
    pub km_per_liter: f64,
    pub harga_bbm: u64,
}

impl Default for Setelan {
    fn default() -> Self {
        Self { km_per_liter: 12.0, harga_bbm: 10_000 }
    }
}

/// Satu tempat di album. Foto-foto di tempat yang sama menunjuk ke lokasi yang sama.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lokasi {
    pub id: String,
    pub nama: String,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lng: Option<f64>,
}

impl Lokasi {
    fn titik(&self) -> Option<(f64, f64)> {
        self.lat.zip(self.lng)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FotoAlbum {
    pub id: String,
    /// Id lokasinya.
    pub lokasi: String,
    /// YYYY-MM-DD
    pub tanggal: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Album {
    pub lokasi: Vec<Lokasi>,
    pub foto: Vec<FotoAlbum>,
}

/// Tempat dan tanggal foto seperti yang diisi pengguna.
#[derive(Clone, Debug, Deserialize)]
pub struct RincianFoto {
    pub nama: String,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lng: Option<f64>,
    pub tanggal: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Isi {
    pub tempat: Vec<TempatSimpan>,
    pub perjalanan: Vec<Perjalanan>,
    pub setelan: Setelan,
    /// Hanya terisi di file. Untuk dibaca, pakai `Simpan::album`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<Album>,
}

/// Yang boleh dilihat orang lewat tautan: tanpa titik berangkat, penginapan, biaya, dan catatan pribadi.
#[derive(Debug, Serialize)]
pub struct Cerita {
    nama: String,
    cerita: String,
    hari: Vec<HariCerita>,
    foto: Vec<String>,
}

#[derive(Debug, Serialize)]
struct HariCerita {
    tanggal: String,
    perhentian: Vec<HentiCerita>,
}

#[derive(Debug, Serialize)]
struct HentiCerita {
    id: String,
    nama: String,
    jenis: Jenis,
    catatan: String,
    lat: f64,
    lng: f64,
}

/// Alasan sesuatu tidak tersimpan, ditulis untuk dibaca pengguna.
#[derive(Clone, Debug, PartialEq)]
pub enum Gagal {
    /// Isiannya tidak sah.
    Isian(String),
    /// Tempat penyimpanannya bermasalah.
    Server(String),
}

impl Gagal {
    pub fn pesan(&self) -> &str {
        let (Self::Isian(p) | Self::Server(p)) = self;
        p
    }
}

fn isian<T>(pesan: impl Into<String>) -> Hasil<T> {
    Err(Gagal::Isian(pesan.into()))
}

pub type Hasil<T> = Result<T, Gagal>;

fn titik_sah(lat: f64, lng: f64) -> bool {
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lng)
}

fn teks_sah(teks: &str, maks: usize) -> bool {
    teks.chars().count() <= maks
}

/// Kode acak 128 bit dari sistem operasi.
fn kode_acak() -> Hasil<String> {
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| {
        eprintln!("Tidak bisa membuat kode acak: {e}");
        Gagal::Server("Server tidak bisa menyimpan sekarang. Coba lagi sebentar lagi".into())
    })?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn kode_sah(k: &str) -> bool {
    k.len() == 32 && k.bytes().all(|b| b.is_ascii_hexdigit())
}

/// File yang rusak tidak ditimpa, supaya data lama masih bisa diselamatkan.
pub fn baca_json<T: DeserializeOwned + Default>(berkas: &Path) -> Result<T, String> {
    match std::fs::read_to_string(berkas) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("{} tidak bisa dibaca: {e}", berkas.display())),
        Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{} rusak: {e}", berkas.display())),
    }
}

/// Ditulis ke file sementara dulu, supaya mati listrik tidak meninggalkan file setengah jadi.
pub fn tulis_json<T: Serialize>(berkas: &Path, isi: &T) -> Hasil<()> {
    let sementara = berkas.with_extension("tmp");
    let tulis = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&sementara)?;
        f.write_all(&serde_json::to_vec(isi)?)?;
        f.sync_all()?;
        std::fs::rename(&sementara, berkas)
    };
    tulis().map_err(|e| {
        eprintln!("Gagal menyimpan {}: {e}", berkas.display());
        Gagal::Server("Data tidak bisa disimpan di server".into())
    })
}

/// Penyimpanan di folder server.
pub struct Berkas {
    folder: PathBuf,
    isi: Mutex<Isi>,
    aktivitas: Aktivitas,
}

impl Berkas {
    fn isi(&self) -> Isi {
        self.isi.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Perubahan baru berlaku setelah berhasil ditulis ke disk.
    fn ubah(&self, f: impl FnOnce(&mut Isi)) -> Hasil<()> {
        let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        let mut baru = isi.clone();
        f(&mut baru);
        tulis_json(&self.folder.join("data.json"), &baru)?;
        *isi = baru;
        Ok(())
    }

    fn jalur_foto(&self, id: &str) -> PathBuf {
        self.folder.join("foto").join(format!("{id}.jpg"))
    }
}

/// Mengganti yang id-nya sama, atau menambahkannya di akhir.
fn pasang<T>(daftar: &mut Vec<T>, baru: T, id: impl Fn(&T) -> &str) {
    match daftar.iter().position(|x| id(x) == id(&baru)) {
        Some(n) => daftar[n] = baru,
        None => daftar.push(baru),
    }
}

enum Gudang {
    Berkas(Box<Berkas>),
    Supabase(Supabase),
}

impl Gudang {
    async fn semua(&self) -> Hasil<Isi> {
        match self {
            Self::Berkas(b) => Ok(Isi { album: None, ..b.isi() }),
            Self::Supabase(s) => s.semua().await,
        }
    }
    async fn album(&self) -> Hasil<Album> {
        match self {
            Self::Berkas(b) => Ok(b.isi().album.unwrap_or_default()),
            Self::Supabase(s) => s.album().await,
        }
    }
    async fn taruh_lokasi(&self, l: &Lokasi) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| pasang(&mut i.album.get_or_insert_default().lokasi, l.clone(), |x| &x.id)),
            Self::Supabase(s) => s.taruh_lokasi(l).await,
        }
    }
    async fn buang_lokasi(&self, id: &str) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| i.album.get_or_insert_default().lokasi.retain(|l| l.id != id)),
            Self::Supabase(s) => s.buang_lokasi(id).await,
        }
    }
    async fn taruh_foto_album(&self, f: &FotoAlbum) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| pasang(&mut i.album.get_or_insert_default().foto, f.clone(), |x| &x.id)),
            Self::Supabase(s) => s.taruh_foto_album(f).await,
        }
    }
    async fn buang_foto_album(&self, id: &str) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| i.album.get_or_insert_default().foto.retain(|f| f.id != id)),
            Self::Supabase(s) => s.buang_foto_album(id).await,
        }
    }
    async fn tempat(&self) -> Hasil<Vec<TempatSimpan>> {
        match self {
            Self::Berkas(b) => Ok(b.isi().tempat),
            Self::Supabase(s) => s.tempat().await,
        }
    }
    async fn taruh_tempat(&self, t: TempatSimpan) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| pasang(&mut i.tempat, t, |x| &x.id)),
            Self::Supabase(s) => s.taruh_tempat(&t).await,
        }
    }
    async fn buang_tempat(&self, id: &str) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| i.tempat.retain(|t| t.id != id)),
            Self::Supabase(s) => s.buang_tempat(id).await,
        }
    }
    async fn taruh_setelan(&self, baru: Setelan) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| i.setelan = baru),
            Self::Supabase(s) => s.taruh_setelan(&baru).await,
        }
    }
    async fn perjalanan(&self, id: &str) -> Hasil<Option<Perjalanan>> {
        match self {
            Self::Berkas(b) => Ok(b.isi().perjalanan.into_iter().find(|p| p.id == id)),
            Self::Supabase(s) => s.perjalanan("id", id).await,
        }
    }
    async fn dibagikan(&self, kode: &str) -> Hasil<Option<Perjalanan>> {
        match self {
            Self::Berkas(b) => Ok(b.isi().perjalanan.into_iter().find(|p| p.bagikan.as_deref() == Some(kode))),
            Self::Supabase(s) => s.perjalanan("bagikan", kode).await,
        }
    }
    async fn taruh_perjalanan(&self, p: &Perjalanan) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| pasang(&mut i.perjalanan, p.clone(), |x| &x.id)),
            Self::Supabase(s) => s.taruh_perjalanan(p).await,
        }
    }
    async fn buang_perjalanan(&self, id: &str) -> Hasil<()> {
        match self {
            Self::Berkas(b) => b.ubah(|i| i.perjalanan.retain(|p| p.id != id)),
            Self::Supabase(s) => s.buang_perjalanan(id).await,
        }
    }
    async fn taruh_foto(&self, id: &str, isi: Vec<u8>) -> Hasil<()> {
        match self {
            Self::Berkas(b) => std::fs::write(b.jalur_foto(id), isi).map_err(|e| {
                eprintln!("Gagal menyimpan foto: {e}");
                Gagal::Server("Foto tidak bisa disimpan di server".into())
            }),
            Self::Supabase(s) => s.taruh_foto(id, isi).await,
        }
    }
    async fn foto(&self, id: &str) -> Hasil<Option<Vec<u8>>> {
        match self {
            Self::Berkas(b) => Ok(std::fs::read(b.jalur_foto(id)).ok()),
            Self::Supabase(s) => s.foto(id).await,
        }
    }
    /// Dipanggil setelah fotonya tidak lagi tercatat, jadi kegagalan di sini cukup ditulis di log.
    async fn buang_foto(&self, id: &[String]) {
        match self {
            _ if id.is_empty() => {}
            Self::Berkas(b) => id.iter().for_each(|i| {
                let _ = std::fs::remove_file(b.jalur_foto(i));
            }),
            Self::Supabase(s) => {
                if s.buang_foto(id).await.is_err() {
                    eprintln!("Foto ini masih tertinggal di Supabase Storage: {}", id.join(", "));
                }
            }
        }
    }
}

pub struct Simpan {
    gudang: Gudang,
    /// Perubahan perjalanan membaca lalu menulis, jadi dikerjakan satu per satu.
    giliran: tokio::sync::Mutex<()>,
}

impl Simpan {
    pub fn berkas(folder: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(folder.join("foto")).map_err(|e| format!("Folder data {} tidak bisa dibuat: {e}", folder.display()))?;
        let isi = baca_json(&folder.join("data.json"))?;
        let aktivitas = Aktivitas::buka(folder.join("aktivitas.json"));
        Ok(Self::dengan(Gudang::Berkas(Box::new(Berkas { folder, isi: Mutex::new(isi), aktivitas }))))
    }

    pub fn supabase(s: Supabase) -> Self {
        Self::dengan(Gudang::Supabase(s))
    }

    fn dengan(gudang: Gudang) -> Self {
        Self { gudang, giliran: Default::default() }
    }

    pub async fn semua(&self) -> Hasil<Isi> {
        self.gudang.semua().await
    }

    pub async fn tempat(&self) -> Hasil<Vec<TempatSimpan>> {
        self.gudang.tempat().await
    }

    pub async fn simpan_tempat(&self, t: TempatSimpan) -> Hasil<()> {
        let sah = !t.id.is_empty()
            && !t.nama.trim().is_empty()
            && teks_sah(&t.id, 300)
            && teks_sah(&t.nama, 200)
            && teks_sah(&t.catatan, 500)
            && teks_sah(&t.pribadi, 1000)
            && t.nilai <= 5
            && titik_sah(t.lat, t.lng);
        if !sah {
            return isian("Data tempat tidak lengkap atau terlalu panjang");
        }
        let _giliran = self.giliran.lock().await;
        let ada = self.gudang.tempat().await?;
        if ada.len() >= MAKS_TEMPAT && !ada.iter().any(|x| x.id == t.id) {
            return isian("Tempat tersimpan sudah penuh");
        }
        self.gudang.taruh_tempat(t).await
    }

    pub async fn hapus_tempat(&self, id: &str) -> Hasil<()> {
        self.gudang.buang_tempat(id).await
    }

    pub async fn atur(&self, s: Setelan) -> Hasil<()> {
        if !(1.0..=100.0).contains(&s.km_per_liter) || !(1_000..=100_000).contains(&s.harga_bbm) {
            return isian("Konsumsi bensin harus 1 sampai 100 km per liter, dan harganya 1.000 sampai 100.000 rupiah");
        }
        self.gudang.taruh_setelan(s).await
    }

    pub async fn tambah_perjalanan(&self, mut p: Perjalanan) -> Hasil<Perjalanan> {
        periksa_perjalanan(&p)?;
        (p.id, p.foto, p.bagikan) = (kode_acak()?, vec![], None);
        let _giliran = self.giliran.lock().await;
        if self.gudang.semua().await?.perjalanan.len() >= MAKS_PERJALANAN {
            return isian("Daftar perjalanan sudah penuh. Hapus yang tidak dipakai");
        }
        self.gudang.taruh_perjalanan(&p).await?;
        Ok(p)
    }

    /// `None` berarti perjalanannya tidak ada.
    async fn ubah_perjalanan<T>(&self, id: &str, f: impl FnOnce(&mut Perjalanan) -> Hasil<T>) -> Hasil<Option<T>> {
        let _giliran = self.giliran.lock().await;
        let Some(mut p) = self.gudang.perjalanan(id).await? else { return Ok(None) };
        let hasil = f(&mut p)?;
        self.gudang.taruh_perjalanan(&p).await?;
        Ok(Some(hasil))
    }

    pub async fn ganti_perjalanan(&self, id: &str, mut p: Perjalanan) -> Hasil<Option<Perjalanan>> {
        periksa_perjalanan(&p)?;
        self.ubah_perjalanan(id, |lama| {
            (p.id, p.foto, p.bagikan) = (lama.id.clone(), lama.foto.clone(), lama.bagikan.clone());
            *lama = p.clone();
            Ok(p)
        })
        .await
    }

    pub async fn hapus_perjalanan(&self, id: &str) -> Hasil<()> {
        let _giliran = self.giliran.lock().await;
        if let Some(p) = self.gudang.perjalanan(id).await? {
            self.gudang.buang_perjalanan(id).await?;
            self.gudang.buang_foto(&p.foto).await;
        }
        Ok(())
    }

    pub async fn atur_bagikan(&self, id: &str, nyala: bool) -> Hasil<Option<Option<String>>> {
        let kode = kode_acak()?;
        self.ubah_perjalanan(id, |p| {
            p.bagikan = if nyala { p.bagikan.take().or(Some(kode)) } else { None };
            Ok(p.bagikan.clone())
        })
        .await
    }

    pub async fn tambah_foto(&self, perjalanan: &str, isi: Vec<u8>) -> Hasil<Option<String>> {
        periksa_foto(&isi)?;
        match self.gudang.perjalanan(perjalanan).await? {
            None => return Ok(None),
            Some(p) if p.foto.len() >= MAKS_FOTO => return isian(format!("Satu perjalanan paling banyak {MAKS_FOTO} foto")),
            _ => {}
        }
        let id = kode_acak()?;
        self.gudang.taruh_foto(&id, isi).await?;
        let hasil = self
            .ubah_perjalanan(perjalanan, |p| {
                p.foto.push(id.clone());
                Ok(id.clone())
            })
            .await;
        if !matches!(hasil, Ok(Some(_))) {
            self.gudang.buang_foto(&[id]).await;
        }
        hasil
    }

    pub async fn hapus_foto(&self, perjalanan: &str, foto: &str) -> Hasil<()> {
        let ada = self
            .ubah_perjalanan(perjalanan, |p| {
                let semula = p.foto.len();
                p.foto.retain(|f| f != foto);
                Ok(p.foto.len() < semula)
            })
            .await?;
        if ada == Some(true) {
            self.gudang.buang_foto(&[foto.to_string()]).await;
        }
        Ok(())
    }

    pub async fn foto(&self, id: &str) -> Hasil<Option<Vec<u8>>> {
        if kode_sah(id) { self.gudang.foto(id).await } else { Ok(None) }
    }

    pub async fn album(&self) -> Hasil<Album> {
        self.gudang.album().await
    }

    /// Lokasi yang sama dipakai lagi, atau dibuat bila belum ada.
    async fn lokasi_untuk(&self, album: &Album, r: &RincianFoto) -> Hasil<String> {
        let titik = r.lat.zip(r.lng);
        if let Some(l) = selokasi(album, &r.nama, titik, None) {
            if let (None, Some((lat, lng))) = (l.titik(), titik) {
                self.gudang.taruh_lokasi(&Lokasi { lat: Some(lat), lng: Some(lng), ..l.clone() }).await?;
            }
            return Ok(l.id.clone());
        }
        let l = Lokasi { id: kode_acak()?, nama: rapi(&r.nama), lat: titik.map(|t| t.0), lng: titik.map(|t| t.1) };
        self.gudang.taruh_lokasi(&l).await?;
        Ok(l.id)
    }

    /// Lokasi tanpa foto tidak perlu disimpan. Dibaca ulang karena baru saja berubah.
    async fn rapikan_lokasi(&self) -> Hasil<Album> {
        let mut album = self.gudang.album().await?;
        let (dipakai, kosong): (Vec<_>, Vec<_>) = album.lokasi.into_iter().partition(|l| album.foto.iter().any(|f| f.lokasi == l.id));
        for l in kosong {
            self.gudang.buang_lokasi(&l.id).await?;
        }
        album.lokasi = dipakai;
        Ok(album)
    }

    pub async fn tambah_album(&self, isi: Vec<u8>, r: RincianFoto) -> Hasil<Album> {
        periksa_foto(&isi)?;
        periksa_rincian(&r)?;
        let _giliran = self.giliran.lock().await;
        // Dibaca dulu, supaya foto tidak terunggah bila tabel albumnya belum dibuat.
        let album = self.gudang.album().await?;
        if album.foto.len() >= MAKS_ALBUM {
            return isian(format!("Album sudah penuh, paling banyak {MAKS_ALBUM} foto"));
        }
        let id = kode_acak()?;
        self.gudang.taruh_foto(&id, isi).await?;
        let catat = async {
            let lokasi = self.lokasi_untuk(&album, &r).await?;
            self.gudang.taruh_foto_album(&FotoAlbum { id: id.clone(), lokasi, tanggal: r.tanggal.clone() }).await
        };
        if let Err(e) = catat.await {
            self.gudang.buang_foto(&[id]).await;
            return Err(e);
        }
        self.gudang.album().await
    }

    /// `None` berarti fotonya tidak ada.
    pub async fn pindah_album(&self, id: &str, r: RincianFoto) -> Hasil<Option<Album>> {
        periksa_rincian(&r)?;
        let _giliran = self.giliran.lock().await;
        let album = self.gudang.album().await?;
        if !album.foto.iter().any(|f| f.id == id) {
            return Ok(None);
        }
        let lokasi = self.lokasi_untuk(&album, &r).await?;
        self.gudang.taruh_foto_album(&FotoAlbum { id: id.into(), lokasi, tanggal: r.tanggal }).await?;
        self.rapikan_lokasi().await.map(Some)
    }

    pub async fn hapus_album(&self, id: &str) -> Hasil<Album> {
        let _giliran = self.giliran.lock().await;
        let ada = self.gudang.album().await?.foto.iter().any(|f| f.id == id);
        if ada {
            self.gudang.buang_foto_album(id).await?;
            self.gudang.buang_foto(&[id.to_string()]).await;
        }
        self.rapikan_lokasi().await
    }

    /// Mengganti nama lokasi. Bila namanya sama dengan lokasi lain di dekatnya, keduanya digabung.
    pub async fn ganti_lokasi(&self, id: &str, nama: &str) -> Hasil<Option<Album>> {
        periksa_nama_lokasi(nama)?;
        let _giliran = self.giliran.lock().await;
        let album = self.gudang.album().await?;
        let Some(l) = album.lokasi.iter().find(|l| l.id == id) else { return Ok(None) };
        match selokasi(&album, nama, l.titik(), Some(id)) {
            None => self.gudang.taruh_lokasi(&Lokasi { nama: rapi(nama), ..l.clone() }).await?,
            Some(tujuan) => {
                if let (None, Some(_)) = (tujuan.titik(), l.titik()) {
                    self.gudang.taruh_lokasi(&Lokasi { lat: l.lat, lng: l.lng, ..tujuan.clone() }).await?;
                }
                for f in album.foto.iter().filter(|f| f.lokasi == id) {
                    self.gudang.taruh_foto_album(&FotoAlbum { lokasi: tujuan.id.clone(), ..f.clone() }).await?;
                }
            }
        }
        self.rapikan_lokasi().await.map(Some)
    }

    async fn dibagikan(&self, kode: &str) -> Hasil<Option<Perjalanan>> {
        if kode_sah(kode) { self.gudang.dibagikan(kode).await } else { Ok(None) }
    }

    pub async fn cerita(&self, kode: &str) -> Hasil<Option<Cerita>> {
        let Some(p) = self.dibagikan(kode).await? else { return Ok(None) };
        // Setelah perjalanan selesai, ceritanya hanya berisi yang benar-benar didatangi.
        let didatangi = p.status == StatusJalan::Selesai && p.hari.iter().any(|h| h.perhentian.iter().any(|x| x.sampai.is_some()));
        let hari = p.hari.into_iter().map(|h| HariCerita {
            tanggal: h.tanggal,
            perhentian: h
                .perhentian
                .into_iter()
                .filter(|x| if didatangi { x.sampai.is_some() } else { !x.dilewati })
                .map(|x| HentiCerita { id: x.id, nama: x.nama, jenis: x.jenis, catatan: x.catatan, lat: x.lat, lng: x.lng })
                .collect(),
        });
        Ok(Some(Cerita { nama: p.nama, cerita: p.cerita, hari: hari.collect(), foto: p.foto }))
    }

    pub async fn foto_cerita(&self, kode: &str, foto: &str) -> Hasil<Option<Vec<u8>>> {
        match self.dibagikan(kode).await? {
            Some(p) if p.foto.iter().any(|f| f == foto) => self.foto(foto).await,
            _ => Ok(None),
        }
    }

    pub async fn catat(&self, c: Catatan) -> Hasil<()> {
        match &self.gudang {
            Gudang::Berkas(b) => b.aktivitas.catat(c),
            Gudang::Supabase(s) => s.catat(&c).await,
        }
    }

    pub async fn riwayat(&self) -> Hasil<Vec<Catatan>> {
        match &self.gudang {
            Gudang::Berkas(b) => Ok(b.aktivitas.semua()),
            Gudang::Supabase(s) => s.riwayat().await,
        }
    }

    pub async fn kosongkan_riwayat(&self) -> Hasil<()> {
        match &self.gudang {
            Gudang::Berkas(b) => b.aktivitas.kosongkan(),
            Gudang::Supabase(s) => s.kosongkan().await,
        }
    }
}

fn periksa_foto(isi: &[u8]) -> Hasil<()> {
    if isi.starts_with(&[0xff, 0xd8, 0xff]) && isi.len() <= MAKS_UKURAN_FOTO { Ok(()) } else { isian("Foto harus JPEG dan paling besar 3 MB") }
}

fn rapi(nama: &str) -> String {
    nama.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn periksa_nama_lokasi(nama: &str) -> Hasil<()> {
    if !nama.trim().is_empty() && teks_sah(nama, 120) { Ok(()) } else { isian("Isi nama lokasinya, paling panjang 120 huruf") }
}

fn periksa_rincian(r: &RincianFoto) -> Hasil<()> {
    periksa_nama_lokasi(&r.nama)?;
    let titik = match (r.lat, r.lng) {
        (None, None) => true,
        (Some(lat), Some(lng)) => titik_sah(lat, lng),
        _ => false,
    };
    let tanggal = r.tanggal.len() == 10 && chrono::NaiveDate::parse_from_str(&r.tanggal, "%Y-%m-%d").is_ok();
    if titik && tanggal { Ok(()) } else { isian("Lokasi atau tanggal foto tidak dikenali") }
}

/// Lokasi dengan nama yang sama dan tidak berjauhan. Yang terdekat didahulukan, lalu yang belum punya titik.
fn selokasi<'a>(album: &'a Album, nama: &str, titik: Option<(f64, f64)>, selain: Option<&str>) -> Option<&'a Lokasi> {
    let nama = rapi(nama).to_lowercase();
    let jarak = |l: &Lokasi| l.titik().zip(titik).map_or(KM_SELOKASI, |(a, b)| km_lurus(a, b));
    album
        .lokasi
        .iter()
        .filter(|l| Some(l.id.as_str()) != selain && rapi(&l.nama).to_lowercase() == nama && jarak(l) <= KM_SELOKASI)
        .min_by(|a, b| jarak(a).total_cmp(&jarak(b)))
}

fn periksa_perjalanan(p: &Perjalanan) -> Hasil<()> {
    let titik = |t: &TitikNama| teks_sah(&t.nama, 200) && titik_sah(t.lat, t.lng);
    let henti = |h: &Henti| {
        let pendek = [&h.tiba, &h.berangkat].iter().all(|t| teks_sah(t, 10)) && h.sampai.as_ref().is_none_or(|t| teks_sah(t, 10));
        pendek
            && teks_sah(&h.id, 300)
            && teks_sah(&h.nama, 200)
            && teks_sah(&h.catatan, 500)
            && h.tujuan_maps.as_ref().is_none_or(|t| teks_sah(t, 500))
            && titik_sah(h.lat, h.lng)
    };
    let hari = |h: &HariJalan| {
        chrono::NaiveDate::parse_from_str(&h.tanggal, "%Y-%m-%d").is_ok()
            && teks_sah(&h.mulai, 10)
            && h.perhentian.len() <= 20
            && titik(&h.asal)
            && h.pulang.as_ref().is_none_or(titik)
            && h.perhentian.iter().all(henti)
    };
    let biaya = |b: &Biaya| teks_sah(&b.id, 50) && teks_sah(&b.keterangan, 200) && b.jumlah <= 1_000_000_000;
    let sah = !p.nama.trim().is_empty()
        && teks_sah(&p.nama, 120)
        && teks_sah(&p.cerita, 10_000)
        && (1..=14).contains(&p.hari.len())
        && p.hari.iter().all(hari)
        && p.biaya.len() <= 300
        && p.biaya.iter().all(biaya)
        && (1..=50).contains(&p.orang);
    if sah { Ok(()) } else { isian("Data perjalanan tidak lengkap atau terlalu panjang") }
}

#[cfg(test)]
mod uji {
    use super::*;

    fn sementara() -> (Simpan, PathBuf) {
        let f = std::env::temp_dir().join(format!("marsneary-{}", kode_acak().unwrap()));
        (Simpan::berkas(f.clone()).unwrap(), f)
    }

    fn contoh() -> Perjalanan {
        serde_json::from_value(serde_json::json!({
            "nama": "Jogja", "cerita": "Seru", "orang": 2,
            "hari": [{ "tanggal": "2026-12-30", "asal": { "nama": "RUMAH-SAYA", "lat": -7.1234, "lng": 110.1 }, "pulang": { "nama": "HOTEL-SAYA", "lat": -7.2, "lng": 110.2 },
                "perhentian": [
                    { "id": "a", "nama": "Keraton", "jenis": "wisata", "lat": -7.8, "lng": 110.3, "km": 1.0, "menit": 5, "durasi": 60, "tiba": "09.00", "berangkat": "10.00" },
                    { "id": "b", "nama": "BATAL", "jenis": "makan", "lat": -7.8, "lng": 110.3, "km": 1.0, "menit": 5, "durasi": 60, "tiba": "11.00", "berangkat": "12.00", "dilewati": true }
                ] }],
            "biaya": [{ "id": "1", "jenis": "tol", "keterangan": "RAHASIA", "jumlah": 50000 }]
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn data_bertahan_dan_cerita_tidak_membocorkan_titik_pribadi() {
        let (s, f) = sementara();
        let p = s.tambah_perjalanan(contoh()).await.unwrap();
        assert!(s.cerita(&p.id).await.unwrap().is_none());
        let kode = s.atur_bagikan(&p.id, true).await.unwrap().unwrap().unwrap();
        assert_eq!(s.atur_bagikan(&p.id, true).await.unwrap().unwrap().unwrap(), kode);
        let publik = serde_json::to_string(&s.cerita(&kode).await.unwrap().unwrap()).unwrap();
        assert!(publik.contains("Keraton"));
        for rahasia in ["RUMAH", "HOTEL", "BATAL", "RAHASIA", "7.1234", "50000"] {
            assert!(!publik.contains(rahasia), "{rahasia}");
        }
        let ulang = Simpan::berkas(f.clone()).unwrap();
        assert_eq!(ulang.semua().await.unwrap().perjalanan.len(), 1);
        s.atur_bagikan(&p.id, false).await.unwrap();
        assert!(s.cerita(&kode).await.unwrap().is_none());
        std::fs::remove_dir_all(f).unwrap();
    }

    #[tokio::test]
    async fn foto_diperiksa_dan_ikut_terhapus() {
        let (s, f) = sementara();
        let p = s.tambah_perjalanan(contoh()).await.unwrap();
        assert!(s.tambah_foto(&p.id, b"<svg onload=alert(1)>".to_vec()).await.is_err());
        let foto = s.tambah_foto(&p.id, vec![0xff, 0xd8, 0xff, 1]).await.unwrap().unwrap();
        // Klien tidak bisa mengarang daftar foto atau tautan publik.
        let mut palsu = contoh();
        (palsu.foto, palsu.bagikan) = (vec!["x".into()], Some("y".into()));
        let baru = s.ganti_perjalanan(&p.id, palsu).await.unwrap().unwrap();
        assert_eq!((baru.foto, baru.bagikan), (vec![foto.clone()], None));
        assert!(s.foto("../data").await.unwrap().is_none() && s.foto(&foto).await.unwrap().is_some());
        let kode = s.atur_bagikan(&p.id, true).await.unwrap().unwrap().unwrap();
        assert!(s.foto_cerita(&kode, &foto).await.unwrap().is_some() && s.foto_cerita(&kode, &kode).await.unwrap().is_none());
        s.hapus_perjalanan(&p.id).await.unwrap();
        assert!(s.foto(&foto).await.unwrap().is_none());
        std::fs::remove_dir_all(f).unwrap();
    }

    #[tokio::test]
    async fn album_menyatukan_tempat_yang_sama() {
        let (s, f) = sementara();
        let jpeg = || vec![0xff, 0xd8, 0xff, 1];
        let r = |nama: &str, titik: Option<(f64, f64)>| RincianFoto { nama: nama.into(), lat: titik.map(|t| t.0), lng: titik.map(|t| t.1), tanggal: "2026-12-28".into() };
        let jogja = Some((-7.8118, 110.3631));
        s.tambah_album(jpeg(), r("Alun-Alun", None)).await.unwrap();
        // Penulisan berbeda dan titiknya menyusul, tetap satu tempat.
        s.tambah_album(jpeg(), r("  alun-alun ", jogja)).await.unwrap();
        let a = s.tambah_album(jpeg(), r("Alun-Alun", Some((-7.8125, 110.3640)))).await.unwrap();
        assert_eq!((a.lokasi.len(), a.foto.len(), a.lokasi[0].titik()), (1, 3, jogja));
        // Nama sama di kota lain, dan nama lain di titik yang sama, tidak menyatu.
        s.tambah_album(jpeg(), r("Alun-Alun", Some((-6.9218, 107.6071)))).await.unwrap();
        let a = s.tambah_album(jpeg(), r("Kedai", jogja)).await.unwrap();
        assert_eq!(a.lokasi.len(), 3);
        // Mengganti nama menjadi sama akan menggabungkan, dan lokasi kosong hilang.
        let kedai = a.lokasi.iter().find(|l| l.nama == "Kedai").unwrap().id.clone();
        let a = s.ganti_lokasi(&kedai, "ALUN-ALUN").await.unwrap().unwrap();
        assert_eq!((a.lokasi.len(), a.foto.iter().filter(|x| x.lokasi == a.lokasi[0].id).count()), (2, 4));
        let pertama = a.foto[0].id.clone();
        let a = s.pindah_album(&pertama, r("Malioboro", None)).await.unwrap().unwrap();
        assert_eq!(a.lokasi.len(), 3);
        let a = s.hapus_album(&pertama).await.unwrap();
        assert_eq!((a.lokasi.len(), a.foto.len()), (2, 4));
        assert!(s.foto(&pertama).await.unwrap().is_none());
        assert!(s.tambah_album(b"<svg>".to_vec(), r("A", None)).await.is_err());
        assert!(s.tambah_album(jpeg(), r(" ", None)).await.is_err());
        assert!(s.pindah_album("x", r("A", None)).await.unwrap().is_none());
        assert_eq!(Simpan::berkas(f.clone()).unwrap().album().await.unwrap(), a);
        assert!(!serde_json::to_string(&s.semua().await.unwrap()).unwrap().contains("album"));
        std::fs::remove_dir_all(f).unwrap();
    }

    #[test]
    fn file_rusak_tidak_ditimpa() {
        let (_, f) = sementara();
        std::fs::write(f.join("data.json"), "{rusak").unwrap();
        assert!(Simpan::berkas(f.clone()).is_err());
        assert_eq!(std::fs::read_to_string(f.join("data.json")).unwrap(), "{rusak");
        std::fs::remove_dir_all(f).unwrap();
    }
}
