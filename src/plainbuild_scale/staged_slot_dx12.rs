use std::path::Path;

use crate::vfs::{normalize, safe_rel};

use super::{
    FrozenSource, MAX_VMT_BYTES, check_vmt_nodes, has_platform_conditional, is_dx_block,
    unsafe_vmt_path,
};

const SLOTS_DX12_MATS_PREFIX: &str = "materials/models/rh_slots/_dx12/";

fn is_dx12_companion_path(rel: &str) -> bool {
    rel.strip_prefix(SLOTS_DX12_MATS_PREFIX)
        .and_then(|rest| rest.strip_suffix(".vmt"))
        .is_some_and(|stem| !stem.is_empty() && !stem.starts_with('/') && !stem.ends_with('/'))
}

fn is_staged_dx12_companion(frozen: &FrozenSource<'_>, rel: &str) -> bool {
    is_dx12_companion_path(rel) && frozen.is_staged_slot_mat(rel)
}

fn is_staged_dx12_source(frozen: &FrozenSource<'_>, rel: &str) -> bool {
    !rel.starts_with(SLOTS_DX12_MATS_PREFIX) && frozen.is_staged_slot_mat(rel)
}

fn parse_strict_vmt(text: &str) -> Result<crate::kv::Node, String> {
    enum Tok<'a> {
        Str(&'a str),
        Open,
        Close,
    }

    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut toks = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        match b {
            b'{' => {
                toks.push(Tok::Open);
                i += 1;
            }
            b'}' => {
                toks.push(Tok::Close);
                i += 1;
            }
            b'"' => {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b'"' {
                    if matches!(bytes[i], b'\n' | b'\r') {
                        return Err("повреждённый синтаксис файла материала (.vmt)".into());
                    }
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err("незакрытая кавычка в файле материала (.vmt)".into());
                }
                toks.push(Tok::Str(&text[start..i]));
                i += 1;
            }
            _ => {
                let start = i;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c.is_ascii_whitespace() || matches!(c, b'{' | b'}' | b'"') {
                        break;
                    }
                    if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
                        break;
                    }
                    i += 1;
                }
                toks.push(Tok::Str(&text[start..i]));
            }
        }
    }

    fn parse_children(
        toks: &[Tok<'_>],
        pos: &mut usize,
        depth: usize,
    ) -> Result<Vec<crate::kv::Node>, String> {
        if depth > 16 {
            return Err("слишком глубокая вложенность блоков в материале (.vmt)".into());
        }
        let mut out = Vec::new();
        loop {
            match toks.get(*pos) {
                Some(Tok::Close) => {
                    *pos += 1;
                    return Ok(out);
                }
                Some(Tok::Str(key)) => {
                    if key.trim().is_empty() {
                        return Err("повреждённый синтаксис файла материала (.vmt)".into());
                    }
                    *pos += 1;
                    match toks.get(*pos) {
                        Some(Tok::Open) => {
                            *pos += 1;
                            let children = parse_children(toks, pos, depth + 1)?;
                            out.push(crate::kv::Node {
                                key: (*key).to_string(),
                                value: crate::kv::Value::Block(children),
                            });
                        }
                        Some(Tok::Str(val)) => {
                            *pos += 1;
                            out.push(crate::kv::Node {
                                key: (*key).to_string(),
                                value: crate::kv::Value::Str((*val).to_string()),
                            });
                        }
                        _ => return Err("повреждённый синтаксис файла материала (.vmt)".into()),
                    }
                }
                _ => return Err("повреждённый синтаксис файла материала (.vmt)".into()),
            }
        }
    }

    let mut pos = 0usize;
    let Some(Tok::Str(root_key)) = toks.get(pos) else {
        return Err("не удалось разобрать файл материала (.vmt)".into());
    };
    if root_key.trim().is_empty() {
        return Err("не удалось разобрать файл материала (.vmt)".into());
    }
    pos += 1;
    if !matches!(toks.get(pos), Some(Tok::Open)) {
        return Err("не удалось разобрать файл материала (.vmt)".into());
    }
    pos += 1;
    let children = parse_children(&toks, &mut pos, 1)?;
    if pos != toks.len() {
        return Err("неподдерживаемая структура файла материала (.vmt)".into());
    }
    Ok(crate::kv::Node {
        key: (*root_key).to_string(),
        value: crate::kv::Value::Block(children),
    })
}

pub(super) fn has_any_dx_block(nodes: &[crate::kv::Node]) -> bool {
    fn walk(n: &crate::kv::Node, root: bool) -> bool {
        if !root && matches!(n.value, crate::kv::Value::Block(_)) && is_dx_block(&n.key) {
            return true;
        }
        n.children().iter().any(|c| walk(c, false))
    }
    nodes.iter().enumerate().any(|(idx, n)| walk(n, idx == 0))
}

fn parse_pbr_tex_ref(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("пустой путь текстуры в PBR-материале".into());
    }
    if unsafe_vmt_path(trimmed) {
        return Err("небезопасный путь текстуры в PBR-материале".into());
    }
    if trimmed.eq_ignore_ascii_case("env_cubemap")
        || (trimmed.starts_with('_') && !trimmed.contains(['/', '\\']))
        || trimmed.starts_with(['[', '{', '$', '%'])
        || trimmed.to_ascii_lowercase().ends_with(".vmt")
    {
        return Err("недопустимая ссылка на текстуру в PBR-материале".into());
    }
    let slash_norm = trimmed.replace('\\', "/").to_ascii_lowercase();
    if !safe_rel(&slash_norm) {
        return Err("недопустимый путь текстуры в PBR-материале".into());
    }
    let clean = slash_norm.strip_prefix("materials/").unwrap_or(&slash_norm);
    let clean = clean.strip_suffix(".vtf").unwrap_or(clean);
    let rel = format!("materials/{clean}.vtf");
    if clean.is_empty()
        || !safe_rel(clean)
        || !safe_rel(&rel)
        || Path::new(&rel)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err("недопустимый путь текстуры в PBR-материале".into());
    }
    Ok(clean.to_string())
}

fn is_valid_pbr_number(raw: &str) -> bool {
    raw.trim().parse::<f32>().is_ok_and(f32::is_finite)
}

fn is_valid_pbr_tint(raw: &str) -> bool {
    let t = raw.trim();
    let inner = if let Some(s) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        s
    } else if let Some(s) = t.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        s
    } else {
        t
    };
    let mut count = 0usize;
    for tok in inner.split_whitespace() {
        if !tok.parse::<f32>().is_ok_and(f32::is_finite) {
            return false;
        }
        count += 1;
    }
    (1..=4).contains(&count)
}

fn is_valid_pbr_transform(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || t.contains(['/', '\\', ':']) {
        return false;
    }
    let mut has_tok = false;
    for w in t.split_whitespace() {
        has_tok = true;
        let low = w.to_ascii_lowercase();
        let ok = matches!(
            low.as_str(),
            "center" | "scale" | "rotate" | "translate" | "matrix"
        ) || w.parse::<f32>().is_ok_and(f32::is_finite);
        if !ok {
            return false;
        }
    }
    has_tok
}

fn is_valid_pbr_surfaceprop(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty()
        && !unsafe_vmt_path(t)
        && !t.contains(['/', '\\', ':', '"', '{', '}'])
        && !t.to_ascii_lowercase().ends_with(".vtf")
        && !t.to_ascii_lowercase().ends_with(".vmt")
}

pub(super) struct StagedDx12Slot {
    pub(super) stock_nodes: Vec<crate::kv::Node>,
    pub(super) companion_clean: String,
    pub(super) companion_rel: String,
}

pub(super) fn parse_staged_dx12_slot_source(
    frozen: &FrozenSource<'_>,
    source_clean: &str,
    source_rel: &str,
    text: &str,
) -> Result<StagedDx12Slot, String> {
    if !is_staged_dx12_source(frozen, source_rel) {
        return Err("условный DirectX-материал не поддерживается".into());
    }
    let root = parse_strict_vmt(text)?;
    if !root.key.eq_ignore_ascii_case("vertexlitgeneric") {
        return Err("условный DirectX-материал не поддерживается".into());
    }

    let mut stock_children = Vec::new();
    let mut dx12_target: Option<&str> = None;

    for child in root.children() {
        match &child.value {
            crate::kv::Value::Block(children) => {
                if !child.key.eq_ignore_ascii_case(">=dx120") || dx12_target.is_some() {
                    return Err("условный DirectX-материал не поддерживается".into());
                }
                let [fb] = children.as_slice() else {
                    return Err("неподдерживаемый блок >=DX120 в материале".into());
                };
                if !fb.key.eq_ignore_ascii_case("$fallbackmaterial") {
                    return Err("неподдерживаемый блок >=DX120 в материале".into());
                }
                let Some(raw_target) = fb.str() else {
                    return Err("неподдерживаемый блок >=DX120 в материале".into());
                };
                dx12_target = Some(raw_target);
            }
            crate::kv::Value::Str(_) => {
                if is_dx_block(&child.key) {
                    return Err("условный DirectX-материал не поддерживается".into());
                }
                stock_children.push(child.clone());
            }
        }
    }

    let Some(raw_target) = dx12_target else {
        return Err("условный DirectX-материал не поддерживается".into());
    };

    let stock_nodes = vec![crate::kv::Node {
        key: root.key.clone(),
        value: crate::kv::Value::Block(stock_children),
    }];
    check_vmt_nodes(&stock_nodes)?;

    let trimmed = raw_target.trim();
    if trimmed.is_empty() || unsafe_vmt_path(trimmed) {
        return Err("небезопасный путь в материале ($fallbackmaterial)".into());
    }
    let slash_norm = trimmed.replace('\\', "/").to_ascii_lowercase();
    if !safe_rel(&slash_norm) {
        return Err("недопустимый путь компаньона в материале ($fallbackmaterial)".into());
    }
    let target_clean = slash_norm.strip_prefix("materials/").unwrap_or(&slash_norm);
    let target_clean = target_clean.strip_suffix(".vmt").unwrap_or(target_clean);
    let target_rel = format!("materials/{target_clean}.vmt");
    if target_clean.is_empty()
        || !safe_rel(target_clean)
        || !safe_rel(&target_rel)
        || Path::new(&target_rel)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err("недопустимый путь компаньона в материале ($fallbackmaterial)".into());
    }
    if target_rel == source_rel || target_clean == source_clean {
        return Err("циклическая ссылка в материале ($fallbackmaterial)".into());
    }
    if !is_staged_dx12_companion(frozen, &target_rel) {
        return Err("условный DirectX-материал не поддерживается".into());
    }

    Ok(StagedDx12Slot {
        stock_nodes,
        companion_clean: target_clean.to_string(),
        companion_rel: target_rel,
    })
}

pub(super) fn parse_staged_pbr_model_companion(
    frozen: &mut FrozenSource<'_>,
    target_rel: &str,
) -> Result<Vec<String>, String> {
    if !is_staged_dx12_companion(frozen, target_rel) {
        return Err(format!("неподдерживаемый PBR-компаньон {target_rel}"));
    }
    let bytes = frozen.read_bounded(target_rel, MAX_VMT_BYTES)?;
    if bytes.contains(&0) {
        return Err(format!("повреждённый файл материала {target_rel}"));
    }
    let raw_text = std::str::from_utf8(&bytes)
        .map_err(|_| format!("нечитаемая кодировка материала {target_rel}"))?;
    let text = raw_text.strip_prefix('\u{feff}').unwrap_or(raw_text);
    if has_platform_conditional(text) {
        return Err(format!("условный материал {target_rel} не поддерживается"));
    }
    let root = parse_strict_vmt(text)?;
    if !root.key.eq_ignore_ascii_case("pbr_model") {
        return Err("PBR-материал не поддерживается".into());
    }

    let mut base_tex: Option<String> = None;
    let mut normal_tex: Option<String> = None;
    let mut mrao_seen = false;
    let mut mrao_tex: Option<String> = None;
    let mut envmap_seen = false;
    let mut envmap_tex: Option<String> = None;

    for child in root.children() {
        let Some(raw_val) = child.str() else {
            return Err("неподдерживаемая структура PBR-материала".into());
        };
        let key = child.key.to_ascii_lowercase();
        match key.as_str() {
            "$basetexture" => {
                if base_tex.is_some() {
                    return Err("дублирующийся параметр $basetexture в PBR-материале".into());
                }
                base_tex = Some(parse_pbr_tex_ref(raw_val)?);
            }
            "$normaltexture" | "$bumpmap" => {
                if normal_tex.is_some() {
                    return Err(
                        "дублирующийся или конфликтующий параметр карты нормалей в PBR-материале"
                            .into(),
                    );
                }
                normal_tex = Some(parse_pbr_tex_ref(raw_val)?);
            }
            "$mraotexture" => {
                if mrao_seen {
                    return Err("дублирующийся параметр $mraotexture в PBR-материале".into());
                }
                mrao_seen = true;
                let trimmed = raw_val.trim();
                if trimmed.is_empty() {
                    return Err("пустой путь текстуры $mraotexture в PBR-материале".into());
                }
                if !unsafe_vmt_path(trimmed)
                    && trimmed.replace('\\', "/").eq_ignore_ascii_case("dev/default_mrao")
                {
                    // Engine sentinel only: no VTF dependency.
                } else {
                    mrao_tex = Some(parse_pbr_tex_ref(raw_val)?);
                }
            }
            "$envmap" => {
                if envmap_seen {
                    return Err("дублирующийся параметр $envmap в PBR-материале".into());
                }
                envmap_seen = true;
                let trimmed = raw_val.trim();
                if trimmed.is_empty() {
                    return Err("пустой путь $envmap в PBR-материале".into());
                }
                if !trimmed.eq_ignore_ascii_case("env_cubemap") {
                    envmap_tex = Some(parse_pbr_tex_ref(raw_val)?);
                }
            }
            "$basetexturetransform" | "$bumptransform" => {
                if !is_valid_pbr_transform(raw_val) {
                    return Err(format!(
                        "недопустимое значение параметра {key} в PBR-материале"
                    ));
                }
            }
            "$color" | "$color2" | "$envmaptint" => {
                if !is_valid_pbr_tint(raw_val) {
                    return Err(format!(
                        "недопустимое значение параметра {key} в PBR-материале"
                    ));
                }
            }
            "$surfaceprop" => {
                if !is_valid_pbr_surfaceprop(raw_val) {
                    return Err(
                        "недопустимое значение параметра $surfaceprop в PBR-материале".into(),
                    );
                }
            }
            "$alphatest"
            | "$alphatestreference"
            | "$nocull"
            | "$nodecal"
            | "$nofog"
            | "$parallax"
            | "$parallaxdepth"
            | "$parallaxcenter" => {
                if !is_valid_pbr_number(raw_val) {
                    return Err(format!(
                        "недопустимое значение параметра {key} в PBR-материале"
                    ));
                }
            }
            _ => {
                return Err(format!("неподдерживаемый параметр {key} в PBR-материале"));
            }
        }
    }

    let Some(base) = base_tex else {
        return Err("в PBR-материале отсутствует $basetexture".into());
    };

    let mut pbr_vtf_refs = vec![base];
    for extra in [normal_tex, mrao_tex, envmap_tex].into_iter().flatten() {
        if !pbr_vtf_refs.contains(&extra) {
            pbr_vtf_refs.push(extra);
        }
    }
    Ok(pbr_vtf_refs)
}

pub(super) fn stock_vmt_materials(stock_nodes: &[crate::kv::Node]) -> Vec<String> {
    let mut out = Vec::new();
    for root in stock_nodes {
        for c in root.children() {
            let Some(v) = c.str() else { continue };
            if ["$bottommaterial", "$underwateroverlay", "$crackmaterial", "$fallbackmaterial"]
                .iter()
                .any(|k| c.key.eq_ignore_ascii_case(k))
                && !v.trim().is_empty()
                && !unsafe_vmt_path(v)
            {
                let m = normalize(v.trim())
                    .trim_start_matches("materials/")
                    .trim_end_matches(".vmt")
                    .to_string();
                if !m.is_empty() && safe_rel(&format!("materials/{m}.vmt")) && !out.contains(&m) {
                    out.push(m);
                }
            }
        }
    }
    out
}
