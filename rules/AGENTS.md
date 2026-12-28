# MLBB Skin Script Harness — Aturan Baku & SOP Kerja

Dokumen ini menjadi panduan wajib bagi agent saat mengekstrak, memodifikasi, memvalidasi, dan mengemas aset skin Mobile Legends: Bang Bang (`dragon2017/assets/`).

---

## 1. Struktur Baku `dragon2017/assets/`

Base path di perangkat Android:
`/sdcard/Android/data/com.mobile.legends/files/dragon2017/assets/`

### 1.1 Prioritas File Utama
Selalu prioritaskan bundle dan bank audio utama per hero (berdasarkan `rules/hero_map.json` dan pola aktual di `docs/dragon2017_tree.txt`):
- **Portrait / UI / Model Showcase**: `UI/android/Hero{hero_id}1_add.unity3d` (contoh: `Hero1011_add.unity3d`), `UI/android/Hero{hero_id}_add.unity3d`, `UI/android/UI_Skill_Hero{hero_id}.unity3d`, `UI/android/HeroShowAnim{hero_id}_add.unity3d`
- **3D Model, VFX, & Animasi In-Game**: `Art/android/` (termasuk subfolder sharded seperti `h/`, `f/`, `m/`, `s/` yang cocok dengan ID hero)
- **Audio & Voice Over (Wwise)**: `Audio/android/sfx_{hero_id}1.2021.bnk`, `Audio/android/vo_{hero_id}1.2021.bnk`, `Audio/android/show_vo_{hero_id}1.2021.bnk`

### 1.2 File & Folder yang Wajib Diabaikan
Jangan tarik, modifikasi, atau masukkan ke paket akhir:
- File patch/duplikat berawalan `zzp1_`, `zzp2_`, atau `zzp_` (mis. `zzp1_FX_UI_...`, `zzp_sfx_1011.2021.bnk`).
- Folder non-hero / sistem: `img/`, `AStarPath/`, dan aset `Tower` (`Tower000.unity3d`, `UI_HeadInfoTower*`, dll.).

---

## 2. Prinsip Teknis Wajib

1. **Dynamic Parsing (Anti-Hardcode)**:
   - **Jangan pernah** meng-hardcode jumlah skill menjadi 3.
   - Selalu baca daftar `Texture2D`, `Sprite`, `Mesh`, dan `AnimationClip` secara dinamis dari `dump.json` hasil `extract_bundle` agar aman untuk hero dengan >3 skill, skill pasif/aktif tambahan, atau perubahan form/ikon.
2. **Integritas `PathID` & Sprite Atlas**:
   - Saat melakukan modifikasi tekstur atau repack `.unity3d`, **wajib pertahankan `PathID`** setiap objek dan **koordinat serta ukuran rect (`m_Rect` / `rect`: `x`, `y`, `width`, `height`)** pada Sprite Atlas.
   - Dimensi tekstur (`width x height`) hasil recolor tidak boleh berubah dari tekstur asli.
3. **Integritas File Output**:
   - Pastikan struktur folder akhir tetap persis di bawah `dragon2017/assets/...`.
   - Tidak boleh ada file berukuran `0 KB` di dalam workspace sebelum dikemas ke `.zip`.

---

## 3. SOP Alur Kerja Modular

Setiap pengerjaan skin script wajib mengikuti tahapan berikut secara berurutan:

1. **Mulai & Identifikasi Hero**
   - Panggil `get_hero_info(hero_name)` untuk mendapatkan `hero_id` dan pola path resmi dari `rules/hero_map.json`.
2. **Tarik Aset 1 Hero**
   - Jalankan `pull_hero_assets(hero_id, target_dir)` untuk menarik aset khusus 1 hero dari perangkat via `adb pull`, otomatis memfilter `zzp1_`/`zzp2_`/`zzp_`, `img/`, `AStarPath/`, dan `Tower`.
3. **Tampilkan Checklist Modular**
   - Ekstrak metadata bundle target dengan `extract_bundle(bundle_path, out_dir)` untuk menghasilkan `dump.json` dan mengekspor otomatis seluruh `Texture2D` ke `out_dir/textures/<name>.png`.
   - Sajikan checklist modul yang tersedia kepada user:
     - `[ ] VFX` (partikel / shader / tekstur efek)
     - `[ ] Portrait / UI` (ikon skill dinamis dari `dump.json`, splash/portrait)
     - `[ ] Audio / VO` (`.bnk` SFX & Voice Over)
     - `[ ] Model 3D` (`Mesh` & material/tekstur hero)
     - `[ ] Animasi` (`AnimationClip`)
4. **Konfirmasi Dry-Run**
   - Tampilkan rencana perubahan (daftar file, target `PathID`, target warna hex / modul yang dipilih) sebagai **dry-run** dan tunggu konfirmasi user sebelum menulis perubahan destruktif.
5. **Eksekusi Selektif & Repack**
   - Jalankan modifikasi hanya pada modul yang disetujui (mis. `recolor_textures(dir_path, target_hex)` untuk VFX/Portrait dengan menjaga ukuran asli dan `PathID`).
   - Untuk setiap modifikasi tekstur **VFX atau Portrait / UI**, **wajib** panggil `repack_texture(bundle_path, image_path, path_id, out_bundle)` untuk menulis ulang tekstur hasil edit ke `.unity3d` di folder staging (`dragon2017/assets/...`) dengan mempertahankan dimensi asli dan `PathID` sebelum tahap validasi.
6. **Validasi & Export `.zip`**
   - Setelah `repack_texture` selesai (untuk modul VFX/Portrait), panggil `validate_and_pack(workspace_dir, zip_name)` untuk memverifikasi struktur `dragon2017/assets/...`, memastikan tidak ada file `0 KB`, dan mengemas hasil akhir menjadi `.zip`.
