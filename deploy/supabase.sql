-- Tabel dan bucket Marsneary. Jalankan di SQL Editor Supabase, dan jalankan lagi setiap kali file ini berubah.
-- Aman dijalankan ulang, data yang sudah ada tidak berubah.
-- RLS aktif tanpa kebijakan apa pun, jadi hanya service_role yang bisa membaca dan menulis.

begin;

create table if not exists public.marsneary_tempat (
  id text primary key,
  nama text not null,
  jenis text not null check (jenis in ('wisata', 'makan', 'kopi')),
  status text not null check (status in ('ingin', 'pernah')),
  nilai smallint not null default 0 check (nilai between 0 and 5),
  catatan text not null default '',
  pribadi text not null default '',
  lat double precision not null,
  lng double precision not null,
  dibuat timestamptz not null default now()
);

create table if not exists public.marsneary_perjalanan (
  id text primary key,
  nama text not null,
  status text not null default 'rencana' check (status in ('rencana', 'jalan', 'selesai')),
  cerita text not null default '',
  hari jsonb not null,
  biaya jsonb not null default '[]',
  orang integer not null default 1 check (orang between 1 and 50),
  foto jsonb not null default '[]',
  bagikan text unique,
  dibuat timestamptz not null default now()
);

create table if not exists public.marsneary_setelan (
  id smallint primary key default 1 check (id = 1),
  km_per_liter double precision not null,
  harga_bbm bigint not null
);

create table if not exists public.marsneary_aktivitas (
  id bigint generated always as identity primary key,
  waktu text not null,
  judul text not null,
  ringkasan text not null,
  status text not null check (status in ('berhasil', 'sebagian', 'gagal')),
  detik integer not null default 0,
  langkah jsonb not null default '[]'
);

-- Album foto. Satu lokasi bisa punya banyak foto.
create table if not exists public.marsneary_lokasi (
  id text primary key,
  nama text not null,
  lat double precision,
  lng double precision,
  dibuat timestamptz not null default now()
);

create table if not exists public.marsneary_album (
  id text primary key,
  lokasi text not null references public.marsneary_lokasi (id),
  tanggal date not null,
  dibuat timestamptz not null default now()
);
create index if not exists marsneary_album_lokasi on public.marsneary_album (lokasi);

alter table public.marsneary_tempat enable row level security;
alter table public.marsneary_perjalanan enable row level security;
alter table public.marsneary_setelan enable row level security;
alter table public.marsneary_aktivitas enable row level security;
alter table public.marsneary_lokasi enable row level security;
alter table public.marsneary_album enable row level security;

revoke all on public.marsneary_tempat, public.marsneary_perjalanan, public.marsneary_setelan, public.marsneary_aktivitas, public.marsneary_lokasi, public.marsneary_album from anon, authenticated;
grant select, insert, update, delete on public.marsneary_tempat, public.marsneary_perjalanan, public.marsneary_setelan, public.marsneary_aktivitas, public.marsneary_lokasi, public.marsneary_album to service_role;

-- Bucket privat. Foto hanya keluar lewat server Marsneary.
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('marsneary-foto', 'marsneary-foto', false, 3145728, array['image/jpeg'])
on conflict (id) do nothing;

commit;

notify pgrst, 'reload schema';
