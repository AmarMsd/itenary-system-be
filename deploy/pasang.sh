#!/usr/bin/env bash
# Membangun, memasang, dan memulai ulang itenary-ai. Dipakai untuk pemasangan pertama dan pembaruan.
# Jalankan sebagai pengguna biasa. sudo hanya dipakai saat memasang.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
TUJUAN=/opt/itenary-ai
RAHASIA=/etc/itenary-ai.env

gagal() { echo "$1" >&2; exit 1; }

[ "$(id -u)" -ne 0 ] || gagal "Jalankan tanpa sudo"
[ -f ../frontend/package.json ] || gagal "Folder frontend tidak ada di sebelah folder backend"
for p in cargo npm cmake cc curl; do
  command -v "$p" >/dev/null || gagal "$p belum terpasang. Lihat README bagian systemd"
done

if ! sudo test -e "$RAHASIA"; then
  sudo install -m 600 -o root -g root .env.example "$RAHASIA"
  gagal "Isi dulu rahasianya: sudo nano $RAHASIA, lalu jalankan lagi skrip ini"
fi
sudo grep -qE '^KATA_SANDI=.{12,}' "$RAHASIA" || gagal "KATA_SANDI di $RAHASIA belum diisi, minimal 12 karakter"

(cd ../frontend && npm ci && npm run build)
cargo build --release --locked

sudo install -d -m 755 "$TUJUAN"
sudo install -m 755 target/release/itenary-ai "$TUJUAN/itenary-ai"
sudo rm -rf "$TUJUAN/dist"
sudo cp -r ../frontend/dist "$TUJUAN/dist"
sudo chown -R root:root "$TUJUAN"
sudo chmod -R a+rX "$TUJUAN"
sudo install -m 644 deploy/itenary-ai.service /etc/systemd/system/itenary-ai.service
sudo systemctl daemon-reload
sudo systemctl enable itenary-ai
sudo systemctl restart itenary-ai

for _ in $(seq 1 10); do
  if systemctl is-active -q itenary-ai && curl -fs -m 2 http://127.0.0.1:8787/api/sehat >/dev/null; then
    echo "itenary-ai berjalan di http://127.0.0.1:8787"
    exit 0
  fi
  sleep 1
done
sudo journalctl -u itenary-ai -n 20 --no-pager
gagal "itenary-ai belum berjalan. Penyebabnya ada di log di atas"
