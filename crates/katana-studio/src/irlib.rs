//! Cabinet IR library: plain .wav files in `<library>/irs`, flat, one file per IR.
//!
//! Filled by `haze import-ir` or by pasting a folder into the Practice page's path field, e.g. an
//! unzipped Tone3000 IR pack. The PC engine plays them in its user IR slot; the Katana itself
//! cannot load IRs, so this is PC mode only.

use std::path::{Path, PathBuf};

/// Longer than this is not a cabinet IR (a DI take, a song): skipped on import.
const MAX_IR_SECONDS: f32 = 2.0;

pub fn dir(root: &Path) -> PathBuf {
    root.join("irs")
}

/// NAM amp captures (`.nam`, same `.t3k.json` credit notes), played as the PC engine's amp.
pub fn nam_dir(root: &Path) -> PathBuf {
    root.join("nam")
}

fn is_wav(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))
}

/// IR files, sorted by name (case-insensitive).
pub fn list(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir(root))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_wav(p))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|p| label(p).to_lowercase());
    v
}

pub fn label(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Files with extension `ext` in `dir`, sorted by name (case-insensitive).
pub fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|p| label(p).to_lowercase());
    v
}

/// One group of the library window: a TONE3000 tone (by its credit note), or the files sharing a
/// `<pack> - ` name prefix (an imported folder), or the loose files.
#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub title: String,
    pub credit: Option<crate::t3k::Credit>,
    /// (file, label shown under the pack: the name without the pack prefix)
    pub items: Vec<(PathBuf, String)>,
}

/// Title of the pseudo-pack of loose files (no prefix, no credit).
pub const LOOSE: &str = "Single files";

/// Group the files of `dir` into packs: TONE3000 tones first (by title), then folder packs, then
/// loose files. Reads the directory and the small credit notes once; nothing is cached.
pub fn packs(dir: &Path, ext: &str) -> Vec<Pack> {
    let mut t3k: Vec<Pack> = vec![];
    let mut folders: Vec<Pack> = vec![];
    let mut loose = Pack {
        title: LOOSE.into(),
        credit: None,
        items: vec![],
    };
    for f in files(dir, ext) {
        let name = label(&f);
        if let Some(c) = crate::t3k::credit(&f) {
            let item = name
                .strip_prefix(&format!("{} - ", crate::t3k::safe(&c.title)))
                .unwrap_or(&name)
                .to_string();
            match t3k.iter_mut().find(|p| {
                p.credit
                    .as_ref()
                    .is_some_and(|pc| pc.tone_id == c.tone_id && pc.title == c.title)
            }) {
                Some(p) => p.items.push((f, item)),
                None => t3k.push(Pack {
                    title: c.title.clone(),
                    credit: Some(c),
                    items: vec![(f, item)],
                }),
            }
        } else if let Some((pre, rest)) = name.split_once(" - ") {
            match folders.iter_mut().find(|p| p.title == pre) {
                Some(p) => p.items.push((f.clone(), rest.to_string())),
                None => folders.push(Pack {
                    title: pre.to_string(),
                    credit: None,
                    items: vec![(f.clone(), rest.to_string())],
                }),
            }
        } else {
            loose.items.push((f, name));
        }
    }
    t3k.sort_by_key(|p| p.title.to_lowercase());
    folders.sort_by_key(|p| p.title.to_lowercase());
    let mut out = t3k;
    out.extend(folders);
    if !loose.items.is_empty() {
        out.push(loose);
    }
    out
}

/// Starred files, as paths relative to the library root (`irs/x.wav`), one per line.
pub fn fav_file(root: &Path) -> PathBuf {
    root.join("favourites-ir.txt")
}

pub fn favourites(root: &Path) -> Vec<String> {
    std::fs::read_to_string(fav_file(root))
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

pub fn is_fav(favs: &[String], root: &Path, p: &Path) -> bool {
    let r = rel(root, p);
    favs.iter().any(|f| *f == r)
}

/// Star or unstar a file; returns the new state.
pub fn toggle_fav(root: &Path, p: &Path) -> Result<bool, String> {
    let mut favs = favourites(root);
    let r = rel(root, p);
    let on = match favs.iter().position(|f| *f == r) {
        Some(i) => {
            favs.remove(i);
            false
        }
        None => {
            favs.push(r);
            true
        }
    };
    let mut body = favs.join("\n");
    body.push('\n');
    std::fs::write(fav_file(root), body).map_err(|e| e.to_string())?;
    Ok(on)
}

/// Move a pack's files (and their credit notes) to `<root>/trash/<kind>/`, never deleting.
/// Returns how many files moved.
pub fn trash(root: &Path, kind: &str, pack: &Pack) -> Result<usize, String> {
    let to = root.join("trash").join(kind);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let mut n = 0;
    for (f, _) in &pack.items {
        let note = f.with_extension("t3k.json");
        for src in [f.clone(), note] {
            if !src.is_file() {
                continue;
            }
            let name = src
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut dst = to.join(&name);
            let mut k = 2;
            while dst.exists() {
                dst = to.join(format!("({k}) {name}"));
                k += 1;
            }
            // same file system as the library: a rename; otherwise copy, then remove
            if std::fs::rename(&src, &dst).is_err() {
                std::fs::copy(&src, &dst)
                    .and_then(|_| std::fs::remove_file(&src))
                    .map_err(|e| e.to_string())?;
            }
        }
        n += 1;
    }
    // stars of files that went to the trash go with them
    let favs = favourites(root);
    let keep: Vec<&String> = favs
        .iter()
        .filter(|r| !pack.items.iter().any(|(f, _)| rel(root, f) == **r))
        .collect();
    if keep.len() != favs.len() {
        let body: String = keep.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(fav_file(root), body).map_err(|e| e.to_string())?;
    }
    Ok(n)
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        let mut kids: Vec<PathBuf> = std::fs::read_dir(p)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        kids.sort();
        kids.iter().for_each(|k| walk(k, out));
    } else if is_wav(p) {
        out.push(p.to_path_buf());
    }
}

/// Copy one .wav or every .wav under a folder into the library. Files from a folder are named
/// `<folder> - <file>`, since IR packs reuse names like `SM57 Cap.wav` across cabinets.
/// Returns the paths now in the library (already present identical files included), in order.
pub fn import(root: &Path, src: &Path) -> Result<Vec<PathBuf>, String> {
    if !src.exists() {
        return Err(format!("nie ma {}", src.display()));
    }
    if src
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("zip"))
    {
        return Err("rozpakuj najpierw archiwum .zip i podaj folder".into());
    }
    let mut files = vec![];
    walk(src, &mut files);
    if files.is_empty() {
        return Err("brak plików .wav".into());
    }
    let dst_dir = dir(root);
    std::fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
    let mut got = vec![];
    let mut skipped = vec![];
    for f in &files {
        match haze_dsp::conv::wav_seconds(f) {
            Ok(s) if s <= MAX_IR_SECONDS => {}
            Ok(s) => {
                skipped.push(format!("{} ({s:.1} s)", label(f)));
                continue;
            }
            Err(e) => {
                skipped.push(format!("{} ({e})", label(f)));
                continue;
            }
        }
        let name = match f
            .parent()
            .filter(|_| src.is_dir())
            .and_then(|p| p.file_name())
        {
            Some(folder) => format!("{} - {}", folder.to_string_lossy(), label(f)),
            None => label(f),
        };
        let bytes = std::fs::read(f).map_err(|e| e.to_string())?;
        let mut dst = dst_dir.join(format!("{name}.wav"));
        let mut n = 2;
        // same name: keep it if it is the same file, otherwise number the new one
        while dst.exists() && std::fs::read(&dst).ok().as_deref() != Some(&bytes[..]) {
            dst = dst_dir.join(format!("{name} ({n}).wav"));
            n += 1;
        }
        if !dst.exists() {
            std::fs::write(&dst, &bytes).map_err(|e| e.to_string())?;
        }
        got.push(dst);
    }
    if !skipped.is_empty() {
        eprintln!("pominięte (nie IR albo zły plik): {}", skipped.join(", "));
    }
    if got.is_empty() {
        return Err("żaden plik nie wygląda na IR (≤ 2 s)".into());
    }
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(p: &Path, secs: f32) {
        let mut x = vec![0f32; (48000.0 * secs) as usize * 2];
        x[0] = 0.9;
        haze_dsp::write_wav(p, 48000, &x).unwrap();
    }

    #[test]
    fn import_folder_names_dedups_and_skips_long() {
        let t = std::env::temp_dir().join(format!("haze-irlib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let pack = t.join("src/Mesa 4x12");
        std::fs::create_dir_all(&pack).unwrap();
        wav(&pack.join("SM57.wav"), 0.2);
        wav(&pack.join("riff.wav"), 3.0);
        let root = t.join("lib");
        let got = import(&root, &t.join("src")).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(label(&got[0]), "Mesa 4x12 - SM57");
        // the same pack again: nothing new
        assert_eq!(import(&root, &t.join("src")).unwrap(), got);
        assert_eq!(list(&root).len(), 1);
        // a different file with the same name gets a number
        wav(&pack.join("SM57.wav"), 0.3);
        import(&root, &t.join("src")).unwrap();
        let names: Vec<String> = list(&root).iter().map(|p| label(p)).collect();
        assert_eq!(names, ["Mesa 4x12 - SM57", "Mesa 4x12 - SM57 (2)"]);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn packs_favourites_and_trash() {
        let t = std::env::temp_dir().join(format!("haze-irpacks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let d = dir(&t);
        std::fs::create_dir_all(&d).unwrap();
        for n in [
            "Mesa 4x12 - SM57",
            "Mesa 4x12 - R121",
            "Vox - Blue",
            "lonely",
        ] {
            wav(&d.join(format!("{n}.wav")), 0.1);
        }
        let c = crate::t3k::Credit {
            tone_id: 9,
            title: "JCM800: 4x12".into(),
            creator: "cabguy".into(),
            license: "cc-by".into(),
            url: "https://www.tone3000.com/tones/x-9".into(),
            gear: String::new(),
        };
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        bytes.extend([0u8; 32]);
        crate::t3k::store(&d, &crate::t3k::safe("JCM800: 4x12 - V30"), &bytes, &c).unwrap();
        let p = packs(&d, "wav");
        let titles: Vec<&str> = p.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, ["JCM800: 4x12", "Mesa 4x12", "Vox", LOOSE]);
        assert_eq!(p[0].items[0].1, "V30");
        assert_eq!(p[0].credit.as_ref().unwrap().creator, "cabguy");
        let items: Vec<&str> = p[1].items.iter().map(|i| i.1.as_str()).collect();
        assert_eq!(items, ["R121", "SM57"]);

        let sm57 = d.join("Mesa 4x12 - SM57.wav");
        assert!(toggle_fav(&t, &sm57).unwrap());
        assert!(toggle_fav(&t, &d.join("lonely.wav")).unwrap());
        assert!(is_fav(&favourites(&t), &t, &sm57));
        assert!(!toggle_fav(&t, &d.join("lonely.wav")).unwrap());
        assert_eq!(favourites(&t), ["irs/Mesa 4x12 - SM57.wav"]);

        // the T3K pack goes with its note; the Mesa pack takes its star along
        assert_eq!(trash(&t, "irs", &p[0]).unwrap(), 1);
        assert!(t.join("trash/irs/JCM800_ 4x12 - V30.t3k.json").is_file());
        assert_eq!(trash(&t, "irs", &p[1]).unwrap(), 2);
        assert!(t.join("trash/irs/Mesa 4x12 - SM57.wav").is_file());
        assert!(favourites(&t).is_empty());
        let left: Vec<String> = packs(&d, "wav").into_iter().map(|p| p.title).collect();
        assert_eq!(left, ["Vox", LOOSE]);
        // a second pack with the same file name does not overwrite the trashed one
        wav(&sm57, 0.2);
        trash(&t, "irs", &packs(&d, "wav")[0].clone()).unwrap();
        let _ = std::fs::remove_dir_all(&t);
    }
}
