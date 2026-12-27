//! Claude membaca pertanyaan menjadi `Bacaan`. Hanya teks pertanyaan yang dikirim.
use anthropic::{
    ApiErrorKind, CallError, Client,
    types::beta::messages::{BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, MessageCreateParams},
};
use schemars::JsonSchema;
use serde::Deserialize;
use std::time::Duration;

const MODEL: &str = "claude-opus-5-6";

const PETUNJUK: &str = "Kamu membaca pertanyaan pengguna aplikasi perjalanan di Indonesia dan mengubahnya menjadi data. \
Jangan menyarankan tempat sendiri; aplikasi yang mencarinya. Isi hanya yang benar-benar disebut atau jelas tersirat.

- Tempat yang disebut sebagai posisi pengguna sekarang masuk `posisi`, bukan `tujuan`. Nama kota atau daerah saja, seperti \"lagi di Bandung\", masuk `kota`, bukan `posisi`.
- `kota` adalah kota tempat pengguna berada atau memulai perjalanan. Isi juga bila `posisi` jelas berada di kota tertentu, misalnya Gedung Sate di Bandung. Tulis lengkap dengan kabupaten bila bukan kota besar, dan provinsinya, misalnya \"Lembang, Bandung Barat, Jawa Barat\" atau \"Malang, Jawa Timur\". Jangan menebaknya dari `tujuan`.
- `tujuan` hanya untuk nama tempat tertentu yang ingin didatangi. Keinginan umum seperti \"pantai\" masuk `keinginan`.
- Satu keinginan ditulis sekali, sesuai urutan disebut. \"Makan sate\" adalah satu keinginan berkategori sate. \"Pantai buat lihat sunset\" adalah dua: pantai dan senja.
- `tahap` menyatakan urutan yang diminta, dihitung bersama untuk `tujuan` dan `keinginan`, mulai dari 1. Naikkan hanya bila urutannya disebut, misalnya dengan \"terus\", \"habis itu\", \"sebelum\", atau \"dulu\". \"Ke pantai lihat sunset terus makan sate\": pantai 1, senja 1, sate 2. Bila urutan tidak disebut, semuanya 1. Hal yang dinikmati di tempat yang sama memakai tahap yang sama.
- Tempat yang sudah dikunjungi atau tidak diinginkan masuk `hindari`.
- \"Besok\", \"lusa\", atau nama hari menjadi `tanggal`, dihitung dari tanggal sekarang. \"Jam 9 pagi\" saja berarti hari ini.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kategori {
    Makan,
    Gudeg,
    Sate,
    Soto,
    Mie,
    Vegetarian,
    Kopi,
    Pantai,
    Candi,
    Museum,
    Sejarah,
    Alam,
    Sejuk,
    Senja,
    Belanja,
    Anak,
    Lainnya,
}

impl Kategori {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Makan => "makan",
            Self::Gudeg => "gudeg",
            Self::Sate => "sate",
            Self::Soto => "soto",
            Self::Mie => "mie",
            Self::Vegetarian => "vegetarian",
            Self::Kopi => "kopi",
            Self::Pantai => "pantai",
            Self::Candi => "candi",
            Self::Museum => "museum",
            Self::Sejarah => "sejarah",
            Self::Alam => "alam",
            Self::Sejuk => "sejuk",
            Self::Senja => "senja",
            Self::Belanja => "belanja",
            Self::Anak => "anak",
            Self::Lainnya => "lainnya",
        }
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct Keinginan {
    pub kategori: Kategori,
    /// Kata singkat yang biasa ada di nama tempatnya, misalnya "sate klathak" atau "batik"
    pub kata_cari: String,
    /// Urutan yang diminta, mulai dari 1
    pub tahap: i32,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct Tujuan {
    pub nama: String,
    /// Urutan yang diminta, mulai dari 1
    pub tahap: i32,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
pub struct Bacaan {
    /// Nama tempat posisi pengguna sekarang, atau null
    pub posisi: Option<String>,
    /// Kota atau daerah tempat pengguna berada, atau null
    pub kota: Option<String>,
    /// Nama tempat tertentu yang ingin didatangi
    pub tujuan: Vec<Tujuan>,
    /// Nama tempat yang tidak diinginkan
    pub hindari: Vec<String>,
    pub keinginan: Vec<Keinginan>,
    /// Total waktu yang dimiliki dalam menit, atau null
    pub batas_menit: Option<i32>,
    /// Tanggal berangkat format YYYY-MM-DD bila bukan hari ini, atau null
    pub tanggal: Option<String>,
    /// Jam berangkat format HH:MM bila disebut, atau null
    pub jam_mulai: Option<String>,
    /// true bila pengguna hanya mau tempat yang dekat
    pub dekat: bool,
}

pub struct Claude(Client);

impl Claude {
    pub fn baru(key: &str, url: Option<String>) -> Result<Self, String> {
        let mut b = Client::builder().api_key(key).timeout(Duration::from_secs(25)).max_retries(1);
        if let Some(u) = url {
            b = b.base_url(u);
        }
        b.build().map(Self).map_err(|e| e.to_string())
    }

    /// Galat berisi kalimat yang aman ditampilkan ke pengguna.
    pub async fn baca(&self, pertanyaan: &str, waktu: &str) -> Result<Bacaan, String> {
        let isi = format!("Sekarang {waktu}.\n\n<pertanyaan>\n{pertanyaan}\n</pertanyaan>");
        let params = MessageCreateParams::new(MODEL, [BetaMessageParam::user(isi)], 16000)
            .system(PETUNJUK)
            .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
            .add_beta("server-side-fallback-2026-07-01")
            .fallbacks(BetaFallbacksParam::Default);
        match self.0.beta().messages().parse::<Bacaan>(params).await {
            Ok(b) => b.parsed_output.map_err(|e| {
                eprintln!("Claude tidak memberi keluaran yang sesuai: {e}");
                "Claude tidak bisa membaca pertanyaan ini".to_string()
            }),
            Err(e) => {
                eprintln!("Claude gagal: {e}");
                Err(match &e {
                    CallError::Api(a) => match a.kind() {
                        ApiErrorKind::Authentication => "API key Claude ditolak",
                        ApiErrorKind::PermissionDenied => "API key Claude tidak punya izin untuk model ini",
                        ApiErrorKind::RateLimit => "Batas pemakaian Claude tercapai",
                        // Saldo habis dan pengaturan akun dilaporkan lewat 400 atau 402.
                        ApiErrorKind::BadRequest | ApiErrorKind::PaymentRequired => {
                            "Permintaan ke Claude ditolak, periksa saldo di Claude Console"
                        }
                        _ => "Claude sedang bermasalah",
                    },
                    CallError::Timeout(_) => "Claude terlalu lama merespons",
                    _ => "Claude tidak bisa dihubungi",
                }
                .to_string())
            }
        }
    }
}
