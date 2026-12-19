//! What the vault holds, whether it is enough for a game, and which of NVIDIA's neural rendering DLLs games get on
//! this PC's graphics card.

use super::index::*;
use super::*;

/// The versions of `nvngx_dlssnr.dll` Deep Fried Chicken says it works with (its 7.0.1 README).
const DLSSNR_KNOWN: &[&str] = &["310.8.0", "310.9.16"];
/// The first ReShade with what Deep Fried Chicken 7 needs of it.
const RESHADE_LEAST: &[u32] = &[6, 8, 0];

/// A graphics card for DLSS 5: an NVIDIA RTX 50, an older RTX, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rtx {
    None,
    Older,
    Fifty,
}

/// What a card's name says it is: "NVIDIA GeForce RTX 5090" or "RTX PRO 6000 Blackwell" an RTX 50, "RTX 4090
/// Laptop GPU", "RTX A6000" or "RTX 5000 Ada Generation" an older one, "GTX 1080" or a Radeon none.
pub(crate) fn rtx_class(name: &str) -> Rtx {
    let upper = name.to_ascii_uppercase();
    let words: Vec<&str> = upper.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let Some(at) = words.iter().position(|w| *w == "RTX") else {
        return Rtx::None;
    };
    if words.contains(&"BLACKWELL") {
        return Rtx::Fifty;
    }
    // "RTX 5880 Ada Generation": a workstation card of the generation before
    if words.contains(&"ADA") {
        return Rtx::Older;
    }
    // A GeForce is numbered by its generation then its tier, 4090 or 5070; a workstation card 5000 or 4500
    let number = words.get(at + 1).copied().unwrap_or("");
    let geforce = number.len() == 4
        && number.bytes().all(|b| b.is_ascii_digit())
        && (b'5'..=b'9').contains(&number.as_bytes()[2]);
    if geforce && &number[..2] >= "50" {
        Rtx::Fifty
    } else {
        Rtx::Older
    }
}

/// The best NVIDIA RTX among the PC's cards (a Radeon beside it does not count), with its name.
pub(crate) fn best_rtx(names: &[String]) -> (Rtx, Option<String>) {
    names
        .iter()
        .map(|name| (rtx_class(name), name))
        .filter(|(class, _)| *class != Rtx::None)
        .max_by_key(|(class, _)| *class)
        .map_or((Rtx::None, None), |(class, name)| (class, Some(name.clone())))
}

fn known_dlssnr(version: Option<&str>) -> bool {
    version.is_some_and(|v| DLSSNR_KNOWN.iter().any(|known| version_key(v).starts_with(&version_key(known))))
}

/// The `nvngx_dlssnr.dll` games get on this card, among those kept. NVIDIA's own runs neural rendering on an RTX
/// 50 alone: on an older RTX only a community one fits. Of those that fit, the last one brought: the player chose
/// it, a later one to try or an earlier one to go back to (D-9). Of several brought together, NVIDIA's own on an RTX
/// 50, then a version Deep Fried Chicken works with, then the latest.
pub(crate) fn chosen_dlssnr(kept: &[NgxKept], rtx: Rtx) -> Option<&NgxKept> {
    kept.iter()
        .enumerate()
        .filter(|(_, n)| n.name == NGX_DLSSNR && (rtx == Rtx::Fifty || n.nvidia_signed == Some(false)))
        .max_by_key(|(at, n)| {
            (
                n.brought,
                rtx == Rtx::Fifty && n.nvidia_signed == Some(true),
                known_dlssnr(n.version.as_deref()),
                version_key(n.version.as_deref().unwrap_or("")),
                *at,
            )
        })
        .map(|(_, n)| n)
}

/// Signatures not asked yet (DLLs an earlier Mango kept): asked of Windows once, then kept in the index.
fn sign_unknown(vault: &Path, index: &mut VaultIndex) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let mut asked = false;
    for n in index.ngx.iter_mut().filter(|n| n.nvidia_signed.is_none()) {
        n.nvidia_signed = Some(is_nvidia_signed(&vault.join(&n.file)));
        asked = true;
    }
    asked
}

/// The DLL of this name at `ngx/`, the one a game gets: `at`, among those kept.
fn give(index: &mut VaultIndex, name: &str, at: usize, placed: Option<(u64, u64)>) {
    for n in index.ngx.iter_mut().filter(|n| n.name == name) {
        (n.active, n.placed) = (false, None);
    }
    (index.ngx[at].active, index.ngx[at].placed) = (true, placed);
}

/// A DLL at `ngx/` that is not the one Mango put there, copied by hand or by an earlier Mango the player went back to,
/// is theirs, and the last one brought: kept with the others, never overwritten (D-8).
fn adopt_changed(vault: &Path, index: &mut VaultIndex) -> bool {
    let mut changed = false;
    for name in [NGX_DLSS, NGX_DLSSNR, NGX_DLSSD, NGX_DLSSG] {
        let there = vault.join("ngx").join(name);
        let Some(stamp) = stamp_of(&there) else {
            continue;
        };
        if index.ngx.iter().any(|n| n.name == name && n.active && n.placed == Some(stamp)) || !is_valid_pe64_file(&there) {
            continue;
        }
        let Ok(sha256) = crate::emulation::engine::sha256_file(&there) else {
            continue;
        };
        let known = index.ngx.iter().position(|n| n.name == name && n.sha256.eq_ignore_ascii_case(&sha256));
        let at = match known {
            Some(at) => at,
            None => {
                let file = format!("ngx/kept/{}", kept_name(&sha256, name));
                if copy_file_atomic(&there, &vault.join(&file)).is_err() {
                    continue;
                }
                index.ngx.push(NgxKept { name: name.to_string(), file, version: read_pe_file_version(&there), sha256, ..NgxKept::default() });
                index.ngx.len() - 1
            }
        };
        if !index.ngx[at].active {
            index.imports += 1;
            index.ngx[at].brought = index.imports;
        }
        give(index, name, at, Some(stamp));
        changed = true;
    }
    changed
}

/// The chosen DLL put where games get it, `ngx/nvngx_dlssnr.dll`, when another one is there, or none, or half of one.
fn settle_dlssnr(vault: &Path, index: &mut VaultIndex, rtx: Option<Rtx>) -> bool {
    // With cards nobody named, the one there stays
    let Some(chosen) = rtx.filter(|rtx| *rtx != Rtx::None).and_then(|rtx| chosen_dlssnr(&index.ngx, rtx)) else {
        return false;
    };
    let there = vault.join("ngx").join(NGX_DLSSNR);
    if chosen.active && chosen.placed.is_some() && chosen.placed == stamp_of(&there) {
        return false;
    }
    let (kept, sha256) = (vault.join(&chosen.file), chosen.sha256.clone());
    let Some(at) = index.ngx.iter().position(|n| n.name == NGX_DLSSNR && n.sha256 == sha256) else {
        return false;
    };
    if copy_file_atomic(&kept, &there).is_err() {
        return false;
    }
    give(index, NGX_DLSSNR, at, stamp_of(&there));
    true
}

/// Counts shader files and checks for a real motion-vector shader pack (LumeniteFX or any
/// non-feeder `.fx` shader) so `DLSS5_Feed.fx` alone does not trigger a false positive.
pub(super) fn inspect_shader_pack(shaders_root: &Path) -> (usize, bool) {
    let shaders_dir = shaders_root.join("Shaders");
    if !shaders_dir.is_dir() {
        return (0, false);
    }
    let mut total_count = 0usize;
    let mut has_pack_fx = false;
    for entry in WalkDir::new(&shaders_dir)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        total_count += 1;
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fx"))
        {
            let stem_lc = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if !stem_lc.contains("dlss5_feed") && !stem_lc.contains("dlss5-feed") {
                has_pack_fx = true;
            }
        }
    }
    (total_count, has_pack_fx)
}

pub(super) fn vault_has_own_files(vault: &Path) -> bool {
    for sub in ["reshade", "dfc", "feeder", "shaders", "ngx", "addons"] {
        let dir = vault.join(sub);
        if !dir.is_dir() {
            continue;
        }
        let has_any = WalkDir::new(&dir)
            .max_depth(MAX_WALK_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
            .any(|e| e.file_type().is_file());
        if has_any {
            return true;
        }
    }
    false
}

/// How many of Deep Fried Chicken's three core files the vault has: its add-on, its settings, its NGX bridge.
fn dfc_core_present(vault: &Path) -> usize {
    let dfc = vault.join("dfc");
    usize::from(dfc.join(DFC_ADDON).is_file() && is_valid_pe64_file(&dfc.join(DFC_ADDON)))
        + usize::from(dfc.join(DFC_CFG).is_file() && is_valid_text_config(&dfc.join(DFC_CFG)))
        + usize::from(dfc.join(DFC_NVNGX).is_file() && is_valid_pe64_file(&dfc.join(DFC_NVNGX)))
}

/// What a game still needs to run with DLSS 5: the same answer for the card and for a start (D-6). A feeder is needed
/// only beside a Deep Fried Chicken from before 7.0, and switched on; shaders never. `rtx`: the PC's best card, when
/// the system said which.
fn lacking(vault: &Path, rt_dir: &Path, index: &VaultIndex, rtx: Option<Rtx>) -> Vec<String> {
    let mut missing: Vec<&str> = Vec::new();
    if cfg!(windows) && rtx == Some(Rtx::None) {
        missing.push("gpu");
    }
    let reshade = vault.join("reshade").join(RESHADE_DLL);
    if !(reshade.is_file() && is_valid_pe64_file(&reshade)) {
        missing.push("reshade");
    } else if read_pe_file_version(&reshade).is_some_and(|v| version_key(&v).as_slice() < RESHADE_LEAST) {
        missing.push("reshade_old");
    }
    let lacks_present = index.dfc.as_ref().is_some_and(|dfc| dfc.missing.iter().any(|file| file == DFC_PRESENT));
    if dfc_core_present(vault) < 3 {
        missing.push("dfc");
    } else if lacks_present {
        // Laid out, it would load and do nothing: seen with the three files Mango 0.8.1 kept of it (D-7)
        missing.push("dfc_partial");
    } else if !dfc_works_alone(index.dfc.as_ref()) {
        let feeder = feeder_dir(vault).join(FEEDER_ADDON);
        let switched_on = index.addons.iter().find(|a| a.id == FEEDER_ID).is_none_or(|a| a.enabled);
        if !(feeder.is_file() && is_valid_pe64_file(&feeder)) {
            missing.push("feeder");
        } else if !switched_on {
            missing.push("feeder_off");
        }
    }
    if resolve_ngx_path(vault, rt_dir, NGX_DLSS).is_none() {
        missing.push("ngx_dlss");
    }
    let nvidia_only = || index.ngx.iter().any(|n| n.name == NGX_DLSSNR && n.active && n.nvidia_signed == Some(true));
    if resolve_ngx_path(vault, rt_dir, NGX_DLSSNR).is_none() {
        missing.push("ngx_dlssnr");
    } else if rtx == Some(Rtx::Older) && nvidia_only() {
        missing.push("ngx_dlssnr_modified");
    }
    missing.into_iter().map(str::to_string).collect()
}

/// Fast launch-time readiness check: what a game needs, read from the vault and its index, WITHOUT asking Windows
/// for a signature nor for the graphics cards under `ENGINE_LOCK`: `gpus` are those the system already gave this
/// session, if any.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn missing_components_in(vault: &Path, rt_dir: &Path, gpus: Cards) -> Vec<String> {
    lacking(vault, rt_dir, &read_index(vault), gpus.map(|names| best_rtx(names).0))
}

/// Inspects the DLSS 5 vault at `vault` (with optional `rt_dir` fallback for `nvngx_dlss*.dll`), for this PC's
/// graphics cards.
pub fn inspect_status_in(vault: &Path, rt_dir: &Path) -> Dlss5Status {
    let gpus = crate::diagnostics::gpu_names();
    let _vault = lock_recover(&VAULT_LOCK);
    inspect_status_held(vault, rt_dir, gpus.as_deref())
}

/// The status for a PC with these graphics cards.
#[cfg(test)]
pub(super) fn inspect_status_with(vault: &Path, rt_dir: &Path, gpus: &[String]) -> Dlss5Status {
    let _vault = lock_recover(&VAULT_LOCK);
    inspect_status_held(vault, rt_dir, Some(gpus))
}

/// The status, by whoever holds `VAULT_LOCK`. The neural rendering DLL games get is chosen for the best RTX among the
/// cards, and put in place.
pub(super) fn inspect_status_held(vault: &Path, rt_dir: &Path, gpus: Cards) -> Dlss5Status {
    sweep_leftovers(vault);
    // A vault an earlier Mango made is set out again once
    let mut index = settled_index(vault);
    let best = gpus.map(best_rtx);
    let rtx = best.as_ref().map(|(rtx, _)| *rtx);
    let gpu = best.and_then(|(_, name)| name);
    let adopted = adopt_changed(vault, &mut index);
    let asked = sign_unknown(vault, &mut index);
    let moved = settle_dlssnr(vault, &mut index, rtx);
    if (adopted || asked || moved) && vault.is_dir() {
        let _ = write_index(vault, &index);
    }

    let reshade_path = vault.join("reshade").join(RESHADE_DLL);
    let reshade_ok = reshade_path.is_file() && is_valid_pe64_file(&reshade_path);
    let reshade = Dlss5ComponentStatus {
        present: reshade_ok,
        version: reshade_ok.then(|| read_pe_file_version(&reshade_path)).flatten(),
        nvidia_signed: None,
        file_count: usize::from(reshade_ok),
    };

    let dfc_count = dfc_core_present(vault);
    let dfc_version = || {
        index
            .dfc
            .as_ref()
            .and_then(|d| d.version.clone())
            .or_else(|| read_pe_file_version(&vault.join("dfc").join(DFC_ADDON)))
    };
    let dfc = Dlss5ComponentStatus {
        present: dfc_count == 3,
        version: (dfc_count == 3).then(dfc_version).flatten(),
        nvidia_signed: None,
        file_count: index.dfc.as_ref().map_or(dfc_count, |d| d.files.max(dfc_count)),
    };

    let feeder_path = feeder_dir(vault).join(FEEDER_ADDON);
    let feeder_ok = feeder_path.is_file() && is_valid_pe64_file(&feeder_path);
    let feeder = Dlss5ComponentStatus {
        present: feeder_ok,
        version: feeder_ok.then(|| read_pe_file_version(&feeder_path)).flatten(),
        nvidia_signed: None,
        file_count: usize::from(feeder_ok),
    };

    let (shader_files, has_pack_fx) = inspect_shader_pack(&vault.join("shaders"));
    let shaders = Dlss5ComponentStatus {
        present: has_pack_fx,
        version: None,
        nvidia_signed: None,
        file_count: shader_files,
    };

    // Signatures as the index keeps them, asked of Windows only for a DLL it does not know (the runtimes')
    let inspect_ngx = |name: &str| -> Dlss5ComponentStatus {
        match resolve_ngx_path(vault, rt_dir, name) {
            Some(path) => {
                let kept = path.starts_with(vault).then(|| index.ngx.iter().find(|n| n.name == name && n.active)).flatten();
                Dlss5ComponentStatus {
                    present: true,
                    version: read_pe_file_version(&path),
                    nvidia_signed: kept.and_then(|n| n.nvidia_signed).or_else(|| Some(is_nvidia_signed(&path))),
                    file_count: 1,
                }
            }
            None => Dlss5ComponentStatus::default(),
        }
    };
    let ngx_dlss = inspect_ngx(NGX_DLSS);
    let ngx_dlssnr = inspect_ngx(NGX_DLSSNR);
    let ngx_dlssd = inspect_ngx(NGX_DLSSD);
    let ngx_dlssg = inspect_ngx(NGX_DLSSG);

    let dlssnr_fits = ngx_dlssnr.present
        && match rtx {
            Some(Rtx::Fifty) | None => true,
            Some(Rtx::Older) => ngx_dlssnr.nvidia_signed == Some(false),
            Some(Rtx::None) => false,
        };
    let feeder_needed = dfc.present && !dfc_works_alone(index.dfc.as_ref());
    let missing = lacking(vault, rt_dir, &index, rtx);

    let dlssnr_known = ngx_dlssnr.present && known_dlssnr(ngx_dlssnr.version.as_deref());
    Dlss5Status {
        supported: cfg!(windows),
        ready: cfg!(windows) && missing.is_empty(),
        has_vault_files: vault_has_own_files(vault),
        vault_dir: vault.to_string_lossy().into_owned(),
        reshade,
        dfc,
        feeder,
        shaders,
        ngx_dlss,
        ngx_dlssnr,
        ngx_dlssd,
        ngx_dlssg,
        missing_components: missing,
        gpu,
        gpu_known: rtx.is_some(),
        gpu_rtx50: rtx == Some(Rtx::Fifty),
        dlssnr_fits,
        dlssnr_known,
        feeder_needed,
        dfc_altered: index.dfc.as_ref().map(|d| d.altered.clone()).unwrap_or_default(),
        dfc_missing: index.dfc.as_ref().map(|d| d.missing.clone()).unwrap_or_default(),
        addons: index
            .addons
            .iter()
            .map(|a| Dlss5AddonStatus { id: a.id.clone(), kind: a.kind.clone(), bits: a.bits, enabled: a.enabled })
            .collect(),
        level: level_in(vault),
    }
}

pub fn inspect_status() -> Dlss5Status {
    inspect_status_in(&dlss5_dir(), &runtimes_dir())
}
