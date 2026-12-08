use super::*;

/// Reads the real database when lazer is installed on the machine running the tests.
#[test]
fn reads_the_local_library() {
    let Some(dir) = lazer_dir() else { return };
    let t = std::time::Instant::now();
    let lib = parse(&dir).unwrap();
    eprintln!("{} sets, {} skins in {:?}", lib.sets.len(), lib.skins.len(), t.elapsed());
    assert!(!lib.sets.is_empty());
    let (_, h) = &lib.sets[lib.sets.len() - 1].files[0];
    assert!(file_path(&dir, h).is_file());
    // what the cache file gives back is what was read
    let stamp = db_stamp(&dir).unwrap();
    cache::save(&dir, stamp, &lib);
    let t = std::time::Instant::now();
    let back = cache::load(&dir, stamp).expect("the cache reads back");
    eprintln!("from the cache in {:?}", t.elapsed());
    assert_eq!((back.sets.len(), back.maps.len(), back.skins.len()), (lib.sets.len(), lib.maps.len(), lib.skins.len()));
    assert!(back.sets.iter().zip(&lib.sets).all(|(a, b)| a.files == b.files));
    assert!(back.skins.iter().zip(&lib.skins).all(|(a, b)| a.name == b.name && a.files == b.files));
    assert!(back.maps.iter().zip(&lib.maps).all(|(a, b)| (a.set, &a.file, &a.title, &a.version, a.stars, &a.background, a.date_ranked, a.user_offset) == (b.set, &b.file, &b.title, &b.version, b.stars, &b.background, b.date_ranked, b.user_offset)));
    // and a cache of another database is not used
    assert!(cache::load(&dir, (stamp.0 + 1, stamp.1)).is_none());
    let maps = &lib.maps;
    // nearly every map has a title, a mapper and a background (a wrong key in a big table leaves many without)
    let n = maps.len();
    eprintln!("no title {}, no creator {}, no bg {}", maps.iter().filter(|m| m.title.is_empty()).count(), maps.iter().filter(|m| m.creator.is_empty()).count(), maps.iter().filter(|m| m.background.is_none()).count());
    assert!(maps.iter().filter(|m| m.title.is_empty()).count() * 100 < n);
    assert!(maps.iter().filter(|m| m.background.is_none()).count() * 10 < n);
    assert!(!maps.is_empty());
    assert!(maps.iter().all(|m| m.file.to_lowercase().ends_with(".osu")));
    assert!(maps.iter().any(|m| !m.title.is_empty() && !m.creator.is_empty() && m.stars > 0.5 && m.stars < 20.0 && m.background.is_some()));
    // the numbers and dates song select sorts by (dates after 2007, when osu! started)
    assert!(maps.iter().filter(|m| m.date_added > 1_167_609_600).count() * 100 > n * 99);
    assert!(maps.iter().any(|m| m.date_ranked.is_some_and(|d| d > 1_167_609_600)));
    assert!(maps.iter().filter(|m| m.bpm > 20.0 && m.bpm < 1000.0 && m.length > 1000.0).count() * 10 > n * 9);
    eprintln!("played {}, ranked {}, submitted {}, with source {}", maps.iter().filter(|m| m.last_played.is_some()).count(), maps.iter().filter(|m| m.date_ranked.is_some()).count(), maps.iter().filter(|m| m.date_submitted.is_some()).count(), maps.iter().filter(|m| !m.source.is_empty()).count());
    let m = random_map(&dir, 7, None).unwrap();
    eprintln!("random map {}", m.display());
    // (a file of the set, read where lazer keeps it)
    let files = set_files(&m).expect("the set's files");
    assert!(files.get(&m.file_name().unwrap().to_string_lossy()).is_file());
    // and one in a star range, which has that rating
    let m = random_map(&dir, 7, Some((5.0, 6.0))).unwrap();
    let name = m.file_name().unwrap().to_string_lossy().to_string();
    assert!(maps.iter().any(|d| d.file == name && (5.0..=6.0).contains(&d.stars)), "{}", m.display());
    // and its rating can be found again from its path
    let s = lazer_map_of(&dir, &m).and_then(|(s, _)| s);
    assert!(s.is_some_and(|s| (5.0..=6.0).contains(&s)), "{s:?} for {}", m.display());
    // a skin is read where lazer keeps it, until it is copied out to be edited
    if let Some(skin) = lib.skins.iter().find(|s| !skin_copied_stamp(&skin_copy_dir(&skin_path(s)).unwrap()).is_file()) {
        let Some(Files::Lazer(_, files)) = skin_files(&skin_path(skin)) else { panic!("the skin's files") };
        assert!(!files.is_empty() && files.values().all(|p| p.is_file()));
    }
}

/// The stand-in folders of earlier versions are read as the names they stand for, and nothing else is.
#[test]
fn old_stand_in_folders_become_names() {
    let work = crate::work_dir();
    let map = work.join("lazer").join("0123456789abcdef").join("Artist - Title (Mapper) [Hard].osu");
    assert_eq!(migrate_path(&map.to_string_lossy()).as_deref(), Some("lazer:0123456789abcdef/Artist - Title (Mapper) [Hard].osu"));
    let skin = work.join("lazer-skins").join("My Skin-0a1b2c3d");
    assert_eq!(migrate_path(&skin.to_string_lossy()).as_deref(), Some("lazer-skin:My Skin-0a1b2c3d"));
    assert_eq!(skin_copy_dir(Path::new("lazer-skin:My Skin-0a1b2c3d")), Some(skin));
    for other in ["C:/osu/Songs/1 a/b.osu", "argon", "lazer:0123/x.osu"] {
        assert_eq!(migrate_path(other), None, "{other}");
    }
    assert_eq!(split_map(Path::new("lazer:0123456789abcdef/a [b].osu")), Some(("0123456789abcdef", "a [b].osu")));
    assert!(set_files(Path::new("C:/osu/Songs/1 a/b.osu")).is_none() && skin_files(Path::new("C:/skins/a")).is_none());
}
