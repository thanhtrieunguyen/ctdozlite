use std::path::PathBuf;
use zalo_rust::storage_manager::{
    check_relocate_free_space, drive_letter_of, filter_relocate_drives, format_drive_option_label,
    relocate_storage_dirs, DriveOption,
};

fn make_drive(letter: &str, label: &str, free_bytes: u64) -> DriveOption {
    let root = PathBuf::from(format!(r"{letter}:\"));
    DriveOption {
        target_storage_dir: root.join("ctdozlite_data"),
        root_path: root,
        drive_letter: letter.to_string(),
        volume_label: label.to_string(),
        free_bytes,
        total_bytes: free_bytes * 2,
    }
}

#[test]
fn format_drive_option_label_omits_prefix_when_volume_label_empty() {
    let opt = make_drive("C", "", 50 * 1024 * 1024 * 1024);
    assert_eq!(format_drive_option_label(&opt), "(C:) - 50.0 GB trống");
}

#[test]
fn format_drive_option_label_includes_name_when_volume_label_present() {
    let opt = make_drive("F", "DATA", 8 * 1024 * 1024 * 1024);
    assert_eq!(format_drive_option_label(&opt), "DATA (F:) - 8.0 GB trống");
}

#[test]
fn filter_relocate_drives_excludes_current_drive_when_matching_case_insensitively() {
    let drives = vec![
        make_drive("C", "", 10_000),
        make_drive("D", "Work", 20_000),
        make_drive("E", "TEMP", 30_000),
    ];
    let filtered = filter_relocate_drives(drives, std::path::Path::new(r"d:\ctdozlite_data"));
    let letters: Vec<&str> = filtered.iter().map(|d| d.drive_letter.as_str()).collect();
    assert_eq!(letters, vec!["C", "E"]);
}

#[test]
fn drive_letter_of_strips_windows_verbatim_prefix_when_present() {
    assert_eq!(
        drive_letter_of(std::path::Path::new(r"\\?\e:\ctdozlite")),
        Some('E')
    );
}

#[test]
fn check_relocate_free_space_rejects_when_destination_smaller_than_needed() {
    let err = check_relocate_free_space(1024 * 1024 * 1024, 512 * 1024 * 1024)
        .expect_err("expected insufficient space error");
    assert!(err.contains("không đủ dung lượng trống"), "unexpected error: {err}");
}

#[test]
fn relocate_storage_dirs_moves_media_and_cache_when_destination_valid() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let old_root = tmp.path().join("old");
    let new_root = tmp.path().join("new").join("ctdozlite_data");
    std::fs::create_dir_all(old_root.join("media").join("123")).expect("mkdir media");
    std::fs::create_dir_all(old_root.join("cache").join("123")).expect("mkdir cache");
    std::fs::write(old_root.join("media").join("123").join("a.jpg"), b"img").expect("write media");
    std::fs::write(old_root.join("cache").join("123").join("b.bin"), b"cache").expect("write cache");

    relocate_storage_dirs(&old_root, &new_root).expect("relocate_storage_dirs");

    assert_eq!(
        std::fs::read(new_root.join("media").join("123").join("a.jpg")).expect("read moved media"),
        b"img"
    );
    assert_eq!(
        std::fs::read(new_root.join("cache").join("123").join("b.bin")).expect("read moved cache"),
        b"cache"
    );
    assert!(!old_root.join("media").exists());
    assert!(!old_root.join("cache").exists());
}
