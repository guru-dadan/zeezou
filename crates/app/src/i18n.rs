//! The words of the app in English and in Bahasa Indonesia.
//!
//! The English text is the key. A text that has no translation shows in English, and a test
//! checks that every text that the app asks for has one.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    English,
    Indonesian,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == Lang::Indonesian as u8 { Lang::Indonesian } else { Lang::English }
}

/// The language to use. `setting` is what the person chose: `en`, `id`, or empty for the language of Windows.
/// `system` is the name of that language, such as `id-ID`.
pub fn resolve(setting: &str, system: &str) -> Lang {
    match setting {
        "en" => Lang::English,
        "id" => Lang::Indonesian,
        _ if system.to_ascii_lowercase().starts_with("id") => Lang::Indonesian,
        _ => Lang::English,
    }
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| INDONESIAN.iter().copied().collect())
}

fn lookup(lang: Lang, english: &str) -> String {
    match lang {
        Lang::Indonesian => table().get(english).map_or_else(|| english.to_string(), |text| (*text).to_string()),
        Lang::English => english.to_string(),
    }
}

/// The text in the language of the app.
pub fn t(english: &str) -> String {
    lookup(current(), english)
}

/// Like `t`, with each `{}` in the text filled by an argument, in order.
pub fn tf(english: &str, args: &[&str]) -> String {
    fill(&t(english), args)
}

fn fill(text: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut args = args.iter();
    let mut rest = text;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        out.push_str(args.next().copied().unwrap_or(""));
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

const INDONESIAN: &[(&str, &str)] = &[
    // The menu and the header
    ("Services", "Layanan"),
    ("Sites", "Situs"),
    ("Packages", "Paket"),
    ("Mail", "Email"),
    ("Backups", "Cadangan"),
    ("Settings", "Pengaturan"),
    ("PHP versions", "Versi PHP"),
    ("Start all", "Jalankan semua"),
    ("Stop all", "Hentikan semua"),
    ("Close", "Tutup"),
    ("Starting...", "Memulai..."),
    ("{} of {} services running", "{} dari {} layanan berjalan"),
    // Jobs
    ("Starting the services...", "Menjalankan layanan..."),
    ("Stopping the services...", "Menghentikan layanan..."),
    ("Starting a service...", "Menjalankan satu layanan..."),
    ("Stopping a service...", "Menghentikan satu layanan..."),
    ("Backing up the databases...", "Mencadangkan database..."),
    ("Installing...", "Memasang..."),
    ("The services are running.", "Layanan berjalan."),
    ("The services are stopped.", "Layanan dihentikan."),
    ("ZeeZou was not running.", "ZeeZou tidak sedang berjalan."),
    ("{} was already running.", "{} sudah berjalan."),
    ("Started {}.", "{} dijalankan."),
    ("{} was already stopped.", "{} sudah berhenti."),
    ("Stopped {}.", "{} dihentikan."),
    ("Installed {} {}.", "{} {} terpasang."),
    ("Open Packages to install it.", "Buka Paket untuk memasangnya."),
    ("There is no MySQL data to back up yet.", "Belum ada data MySQL untuk dicadangkan."),
    ("MySQL {}: no databases yet.", "MySQL {}: belum ada database."),
    ("Saved in data/exports.", "Disimpan di data/exports."),
    ("Saved.{}", "Tersimpan.{}"),
    (" Stop and start the services to use it.", " Hentikan lalu jalankan layanan untuk memakainya."),
    ("{} was added to the www folder.", "{} ditambahkan ke folder www."),
    // Services
    ("Open Packages", "Buka Paket"),
    ("The services are starting.", "Layanan sedang dijalankan."),
    ("The services cannot start yet: {}", "Layanan belum bisa dijalankan: {}"),
    (
        "The services cannot start yet: {} is not installed. Open Packages to install it.",
        "Layanan belum bisa dijalankan: {} belum terpasang. Buka Packages untuk memasangnya.",
    ),
    ("Name", "Nama"),
    ("Version", "Versi"),
    ("Port", "Port"),
    ("Status", "Status"),
    ("Running", "Berjalan"),
    ("Stopped", "Berhenti"),
    ("Not responding", "Tidak merespons"),
    ("Start", "Jalankan"),
    ("Stop", "Hentikan"),
    // Sites
    ("Open", "Buka"),
    (
        "There are no sites yet. Create one below, or put a folder in www.",
        "Belum ada situs. Buat di bawah, atau taruh folder di www.",
    ),
    ("New site name", "Nama situs baru"),
    ("Create site", "Buat situs"),
    ("the default", "bawaan"),
    ("Default (PHP {})", "Bawaan (PHP {})"),
    ("Default (MySQL {})", "Bawaan (MySQL {})"),
    ("PHP version for this site", "Versi PHP untuk situs ini"),
    ("MySQL series for this site", "Seri MySQL untuk situs ini"),
    (
        "A MySQL series has its own databases. To move them, use zez db export and zez db import.",
        "Satu seri MySQL punya database sendiri. Untuk memindahkannya, pakai zez db export dan zez db import.",
    ),
    // PHP versions
    (
        "The version in use applies to every site that has not chosen its own.",
        "Versi yang dipakai berlaku untuk semua situs yang belum memilih sendiri.",
    ),
    ("PHP is not installed. Install it in Packages.", "PHP belum terpasang. Pasang di Paket."),
    ("Add {}", "Tambah {}"),
    (
        "The extension is added. Press Stop all, then Start all, to use it.",
        "Ekstensi sudah ditambahkan. Tekan Hentikan semua, lalu Jalankan semua, untuk memakainya.",
    ),
    ("In use", "Dipakai"),
    ("Installed", "Terpasang"),
    ("Use this version", "Pakai versi ini"),
    ("PHP {} is the default.{}", "PHP {} jadi versi bawaan.{}"),
    // Packages
    (
        "Every download is checked against a SHA-256 checksum before it is used.",
        "Setiap unduhan dicocokkan dengan checksum SHA-256 sebelum dipakai.",
    ),
    ("Update", "Pembaruan"),
    ("Install", "Pasang"),
    ("Web server", "Server web"),
    ("Programming language", "Bahasa pemrograman"),
    ("Database", "Database"),
    ("Email testing", "Uji email"),
    (
        "No package list was found. The packages folder should hold the .toml files that come with ZeeZou.",
        "Daftar paket tidak ditemukan. Folder packages seharusnya berisi file .toml yang ikut dengan ZeeZou.",
    ),
    // Mail
    (
        "Email sent by your sites is caught here and never leaves this computer.",
        "Email yang dikirim situs Anda ditangkap di sini dan tidak pernah keluar dari komputer ini.",
    ),
    (
        "Mailpit is not installed. Install it in Packages to catch email.",
        "Mailpit belum terpasang. Pasang di Paket untuk menangkap email.",
    ),
    ("Mailpit is running.", "Mailpit berjalan."),
    ("Open Mailpit", "Buka Mailpit"),
    ("Open phpMyAdmin", "Buka phpMyAdmin"),
    ("Open Adminer", "Buka Adminer"),
    ("Cache", "Cache"),
    (
        "Adminer asks for the password of the user postgres. It is the last part of the line in the file config/postgres-pgpass-<major>.conf. If you installed Adminer just now, stop and start the services once.",
        "Adminer meminta password pengguna postgres. Itu bagian terakhir dari baris di berkas config/postgres-pgpass-<major>.conf. Jika Adminer baru dipasang, hentikan lalu jalankan layanan sekali.",
    ),
    (
        "Adminer asks for the MySQL password. The root password is in the file config/mysql-client-<series>.ini. If you installed Adminer just now, stop and start the services once.",
        "Adminer meminta password MySQL. Password root ada di berkas config/mysql-client-<series>.ini. Jika Adminer baru dipasang, hentikan lalu jalankan layanan sekali.",
    ),
    ("Database manager", "Pengelola database"),
    (
        "phpMyAdmin asks for a MySQL user. The root password is in the file config/mysql-client-<series>.ini. If you installed phpMyAdmin just now, stop and start the services once.",
        "phpMyAdmin meminta pengguna MySQL. Password root ada di berkas config/mysql-client-<series>.ini. Jika phpMyAdmin baru dipasang, hentikan lalu jalankan layanan sekali.",
    ),
    ("Mailpit is stopped.", "Mailpit berhenti."),
    ("Start Mailpit", "Jalankan Mailpit"),
    (
        "A framework that sends email by SMTP uses host 127.0.0.1 and port 1025, with no user name or password.",
        "Framework yang mengirim email lewat SMTP memakai host 127.0.0.1 dan port 1025, tanpa nama pengguna dan kata sandi.",
    ),
    // Backups
    (
        "Updates never touch your database files. Before a different MySQL version opens them, a copy is saved here.",
        "Pembaruan tidak pernah menyentuh file database Anda. Sebelum versi MySQL lain membukanya, salinannya disimpan di sini.",
    ),
    ("Back up now", "Cadangkan sekarang"),
    (
        "Saves every database as a SQL file in the exports folder. Users and passwords are not saved.",
        "Menyimpan setiap database sebagai file SQL di folder exports. Pengguna dan kata sandi tidak ikut disimpan.",
    ),
    ("Copies made before a MySQL version change", "Salinan sebelum pergantian versi MySQL"),
    ("Exported databases", "Database yang diekspor"),
    ("None yet.", "Belum ada."),
    ("Open this folder", "Buka folder ini"),
    (
        "To export your databases, use zez db export. To bring them back, use zez db import.",
        "Untuk mengekspor database, pakai zez db export. Untuk mengembalikannya, pakai zez db import.",
    ),
    // Settings
    (
        "Changes are saved as you make them. Settings that are not ready are dimmed.",
        "Perubahan tersimpan saat Anda membuatnya. Pengaturan yang belum siap tampak redup.",
    ),
    ("General", "Umum"),
    ("Language", "Bahasa"),
    ("Same as Windows", "Sama dengan Windows"),
    ("Theme", "Tema"),
    ("Same as system", "Sama dengan sistem"),
    ("Light", "Terang"),
    ("Dark", "Gelap"),
    ("Open ZeeZou when the computer starts", "Buka ZeeZou saat komputer menyala"),
    ("Start services when ZeeZou opens", "Jalankan layanan saat ZeeZou dibuka"),
    ("Keep ZeeZou in the tray when the window is closed", "Biarkan ZeeZou di tray saat jendela ditutup"),
    ("Open ZeeZou", "Buka ZeeZou"),
    ("Quit", "Keluar"),
    ("Web port", "Port web"),
    ("Save port", "Simpan port"),
    ("The web port is {}.{}", "Port web sekarang {}.{}"),
    ("Use a number from 1024 to 65535 for the web port.", "Pakai angka 1024 sampai 65535 untuk port web."),
    ("Site addresses ending in .test", "Alamat situs berakhiran .test"),
    ("Needs admin rights. Planned for Phase 5.", "Butuh hak admin. Direncanakan untuk Fase 5."),
    ("Use HTTPS", "Pakai HTTPS"),
    ("Files and updates", "File dan pembaruan"),
    ("Editor", "Editor"),
    (
        "Leave it empty to use the program that the system picks for each file. A full path or a name such as code works.",
        "Kosongkan untuk memakai program pilihan sistem bagi setiap file. Path lengkap atau nama seperti code juga bisa.",
    ),
    ("Save editor", "Simpan editor"),
    ("The editor is saved.", "Editor disimpan."),
    ("That file does not exist. Check the path of the program.", "File itu tidak ada. Periksa path programnya."),
    ("Open in editor", "Buka di editor"),
    ("Open terminal", "Buka terminal"),
    ("Open terminal here", "Buka terminal di sini"),
    ("Could not open the terminal: {}", "Terminal tidak bisa dibuka: {}"),
    ("Save", "Simpan"),
    ("Revert", "Kembalikan"),
    ("Unsaved changes", "Perubahan belum disimpan"),
    ("The file is saved.", "File disimpan."),
    ("Could not save the file: {}", "Tidak bisa menyimpan file: {}"),
    ("This is not valid settings, so it was not saved: {}", "Ini bukan pengaturan yang sah, jadi tidak disimpan: {}"),
    (
        "This file is only shown. It is too big, or it is not text, so it cannot be changed here.",
        "File ini hanya ditampilkan. Terlalu besar atau bukan teks, jadi tidak bisa diubah di sini.",
    ),
    (
        "ZeeZou writes this file again each time the services start, so changes made here do not last.",
        "ZeeZou menulis ulang file ini setiap layanan dijalankan, jadi perubahan di sini tidak bertahan.",
    ),
    ("This file has changes that are not saved.", "File ini punya perubahan yang belum disimpan."),
    ("Save and leave", "Simpan lalu pindah"),
    ("Save and close", "Simpan lalu tutup"),
    (
        "Save or revert the file first. The update restarts ZeeZou.",
        "Simpan atau kembalikan file dulu. Pembaruan memulai ulang ZeeZou.",
    ),
    ("Discard changes", "Buang perubahan"),
    ("Stay", "Tetap di sini"),
    ("Could not open it: {}", "Tidak bisa membukanya: {}"),
    ("Check for updates automatically", "Cek pembaruan otomatis"),
    ("Version {} is available.", "Versi {} tersedia."),
    ("Open the download page", "Buka halaman unduhan"),
    ("Update and restart", "Perbarui dan mulai ulang"),
    (
        "The services are stopped, and ZeeZou starts again by itself.",
        "Layanan dihentikan, lalu ZeeZou menyala lagi sendiri.",
    ),
    ("Updating ZeeZou...", "Memperbarui ZeeZou..."),
    ("ZeeZou {} is installed.", "ZeeZou {} terpasang."),
    ("You have the latest version.", "Anda memakai versi terbaru."),
    ("Could not check for updates: {}", "Tidak bisa memeriksa pembaruan: {}"),
    ("Check now", "Cek sekarang"),
    ("Check for updates", "Cek pembaruan"),
    ("Checking...", "Memeriksa..."),
    ("Version {}", "Versi {}"),
    ("Computer", "Komputer"),
    ("Dashboard", "Dasbor"),
    ("Port {}", "Port {}"),
    ("Address", "Alamat"),
    ("Configuration files", "File konfigurasi"),
    ("Logs", "Catatan (log)"),
    ("This service is not here. Go back to Services.", "Layanan ini tidak ada. Kembali ke Layanan."),
    (
        "Start all and Stop all are at the top. Each service also has a switch of its own.",
        "Jalankan semua dan Hentikan semua ada di atas. Setiap layanan juga punya saklar sendiri.",
    ),
    ("Files", "File"),
    ("The folder of ZeeZou", "Folder ZeeZou"),
    (
        "This asks github.com for the newest version. Nothing about you is sent.",
        "Ini bertanya ke github.com versi terbaru. Tidak ada data tentang Anda yang dikirim.",
    ),
    // Folders and files
    ("This file cannot be opened.", "File ini tidak bisa dibuka."),
    ("This file cannot be read.", "File ini tidak bisa dibaca."),
    ("This file is not text.", "File ini bukan teks."),
    ("... the first {} KB are not shown ...", "... {} KB pertama tidak ditampilkan ..."),
    ("Collapse", "Ciutkan"),
    ("Expand", "Buka"),
    ("Folder", "Folder"),
    ("This folder is empty.", "Folder ini kosong."),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_translation_has_its_placeholders_and_no_twin() {
        let mut seen = HashSet::new();
        for (english, indonesian) in INDONESIAN {
            assert!(seen.insert(*english), "twice in the table: {english}");
            assert!(!indonesian.is_empty(), "empty: {english}");
            assert_eq!(
                english.matches("{}").count(),
                indonesian.matches("{}").count(),
                "placeholders differ: {english}"
            );
        }
    }

    /// The texts inside t("...") and tf("...") in the source files of the app.
    fn asked_for(source: &str) -> Vec<String> {
        let bytes: Vec<char> = source.chars().collect();
        let mut found = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let call = if bytes[i] == 't' && bytes.get(i + 1) == Some(&'(') {
                Some(2)
            } else if bytes[i] == 't' && bytes.get(i + 1) == Some(&'f') && bytes.get(i + 2) == Some(&'(') {
                Some(3)
            } else {
                None
            };
            let after_name = i == 0 || !(bytes[i - 1].is_alphanumeric() || bytes[i - 1] == '_' || bytes[i - 1] == '.');
            if let (Some(len), true) = (call, after_name) {
                let mut j = i + len;
                while bytes.get(j).is_some_and(|c| c.is_whitespace()) {
                    j += 1;
                }
                if bytes.get(j) == Some(&'"') {
                    let mut text = String::new();
                    j += 1;
                    while j < bytes.len() && bytes[j] != '"' {
                        if bytes[j] == '\\' {
                            j += 1;
                            text.push(match bytes[j] {
                                'n' => '\n',
                                other => other,
                            });
                        } else {
                            text.push(bytes[j]);
                        }
                        j += 1;
                    }
                    found.push(text);
                    i = j;
                }
            }
            i += 1;
        }
        found
    }

    #[test]
    fn every_text_the_app_asks_for_is_translated() {
        let sources = [
            ("app.rs", include_str!("app.rs")),
            ("views.rs", include_str!("views.rs")),
            ("tree.rs", include_str!("tree.rs")),
            ("data.rs", include_str!("data.rs")),
            ("tray.rs", include_str!("tray.rs")),
        ];
        let mut asked = 0;
        for (file, source) in sources {
            // The tests of a file may use texts that the app does not.
            let source = source.split("#[cfg(test)]").next().unwrap_or(source);
            for text in asked_for(source) {
                asked += 1;
                assert!(table().contains_key(text.as_str()), "{file}: no Indonesian text for: {text}");
            }
        }
        assert!(asked > 80, "the scan found only {asked} texts, so it is probably broken");
    }

    #[test]
    fn the_scan_reads_a_call_and_skips_other_names() {
        let found = asked_for(
            "let a = t(\"One\"); let b = tf(\n    \"Two {}\",\n    &[x]); let c = set(\"Three\"); let d = x.t(\"Four\");",
        );
        assert_eq!(found, ["One", "Two {}"]);
    }

    #[test]
    fn placeholders_are_filled_in_order() {
        assert_eq!(fill("{} of {} services running", &["2", "4"]), "2 of 4 services running");
        assert_eq!(fill("no holes", &["x"]), "no holes");
        assert_eq!(fill("{} and {}", &["a"]), "a and ");
    }

    #[test]
    fn the_language_follows_the_choice_then_windows() {
        assert_eq!(resolve("id", "en-US"), Lang::Indonesian);
        assert_eq!(resolve("en", "id-ID"), Lang::English);
        assert_eq!(resolve("", "id-ID"), Lang::Indonesian);
        assert_eq!(resolve("", "ID"), Lang::Indonesian);
        assert_eq!(resolve("", "en-US"), Lang::English);
        assert_eq!(resolve("", ""), Lang::English);
    }

    #[test]
    fn a_missing_translation_shows_the_english_text() {
        assert_eq!(lookup(Lang::Indonesian, "Services"), "Layanan");
        assert_eq!(lookup(Lang::Indonesian, "A text with no entry"), "A text with no entry");
        assert_eq!(lookup(Lang::English, "Services"), "Services");
    }
}
