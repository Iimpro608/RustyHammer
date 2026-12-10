use std::collections::{HashMap, HashSet, VecDeque};

use crate::validate::{Aabb, validate_identifier};

const PHY_HEADER_SIZE: usize = 16;
const VPHY_HEADER_SIZE: usize = 28;
const SURFACE_SIZE: usize = 48;
const NODE_SIZE: usize = 28;
const LEDGE_SIZE: usize = 16;
const TRI_SIZE: usize = 16;

const MAX_HULLS: usize = 256;
const MAX_POINTS: usize = 65_536;
const MAX_WORLD_COORD: f64 = 65_536.0;
const METRES_PER_UNIT: f64 = 0.0254;

#[derive(Clone, Debug)]
pub struct ConvexHull {
    /// Unique vertices of this hull in Source local space (units).
    pub verts: Vec<[f64; 3]>,
    /// Outward smooth unit normals, one per vertex in `verts`.
    pub normals: Vec<[f64; 3]>,
    /// Outward CCW triangle indices into `verts`.
    pub tris: Vec<[usize; 3]>,
    pub bounds: Aabb,
    pub volume: f64,
    pub was_flipped: bool,
}

#[derive(Clone, Debug)]
pub struct ValidatedPhy {
    pub checksum: i32,
    pub hulls: Vec<ConvexHull>,
    pub bounds: Aabb,
    pub surfaceprop: String,
    pub mass: Option<f64>,
    pub total_triangles: usize,
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    b.get(at..at + 4)
        .map(|s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    b.get(at..at + 2)
        .map(|s| i16::from_le_bytes([s[0], s[1]]))
}

fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    b.get(at..at + 4)
        .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len3(v: [f64; 3]) -> f64 {
    dot3(v, v).sqrt()
}

fn normalize3(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = len3(v);
    if l.is_finite() && l > 1e-10 {
        Some([v[0] / l, v[1] / l, v[2] / l])
    } else {
        None
    }
}

/// Convert an IVP point in metres to Source local space units:
/// `[ivp_x, ivp_z, -ivp_y] / 0.0254`.
pub fn ivp_metres_to_source_units(ivp: [f64; 3]) -> [f64; 3] {
    [
        ivp[0] / METRES_PER_UNIT,
        ivp[2] / METRES_PER_UNIT,
        -ivp[1] / METRES_PER_UNIT,
    ]
}

fn decode_ledge(data: &[u8], ledge: usize, hull_idx: usize) -> Result<ConvexHull, String> {
    if ledge + LEDGE_SIZE > data.len() {
        return Err(format!("hull #{hull_idx}: ledge header at {ledge} out of bounds"));
    }
    let c_point_offset = i32_at(data, ledge)
        .ok_or_else(|| format!("hull #{hull_idx}: missing c_point_offset"))?;
    let points_base = ledge
        .checked_add_signed(c_point_offset as isize)
        .ok_or_else(|| format!("hull #{hull_idx}: invalid c_point_offset {c_point_offset}"))?;
    let n_tris = i16_at(data, ledge + 12)
        .ok_or_else(|| format!("hull #{hull_idx}: missing n_triangles"))?;
    if !(4..=4096).contains(&n_tris) {
        return Err(format!(
            "hull #{hull_idx}: invalid triangle count {n_tris} (expected 4..=4096)"
        ));
    }
    let tri_table_end = ledge
        .checked_add(LEDGE_SIZE)
        .and_then(|v| v.checked_add((n_tris as usize) * TRI_SIZE))
        .ok_or_else(|| format!("hull #{hull_idx}: triangle table overflow"))?;
    if tri_table_end > data.len() {
        return Err(format!(
            "hull #{hull_idx}: triangle table end {tri_table_end} exceeds solid length {}",
            data.len()
        ));
    }

    let mut raw_to_local: HashMap<u16, usize> = HashMap::new();
    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(n_tris as usize);
    let mut bounds = Aabb::empty();

    for t in 0..n_tris as usize {
        let tri_off = ledge + LEDGE_SIZE + t * TRI_SIZE;
        let mut raw_idx = [0u16; 3];
        for e in 0..3 {
            let edge_word = u32_at(data, tri_off + 4 + e * 4)
                .ok_or_else(|| format!("hull #{hull_idx}: missing edge word"))?;
            raw_idx[e] = (edge_word & 0xffff) as u16;
        }
        if raw_idx[0] == raw_idx[1] || raw_idx[1] == raw_idx[2] || raw_idx[2] == raw_idx[0] {
            return Err(format!(
                "hull #{hull_idx}: triangle #{t} has duplicate vertex index {raw_idx:?}"
            ));
        }

        let mut local_tri = [0usize; 3];
        for e in 0..3 {
            let r = raw_idx[e];
            let li = if let Some(&existing) = raw_to_local.get(&r) {
                existing
            } else {
                let p_off = points_base
                    .checked_add((r as usize) * 16)
                    .ok_or_else(|| format!("hull #{hull_idx}: vertex offset overflow"))?;
                if p_off + 16 > data.len() {
                    return Err(format!(
                        "hull #{hull_idx}: vertex index {r} at offset {p_off} out of bounds"
                    ));
                }
                let ix = f32_at(data, p_off).unwrap() as f64;
                let iy = f32_at(data, p_off + 4).unwrap() as f64;
                let iz = f32_at(data, p_off + 8).unwrap() as f64;
                if !(ix.is_finite() && iy.is_finite() && iz.is_finite())
                    || ix.abs() > 1e4
                    || iy.abs() > 1e4
                    || iz.abs() > 1e4
                {
                    return Err(format!(
                        "hull #{hull_idx}: vertex {r} has invalid IVP coords [{ix}, {iy}, {iz}]"
                    ));
                }
                let src = ivp_metres_to_source_units([ix, iy, iz]);
                if !src.iter().all(|c| c.is_finite() && c.abs() <= MAX_WORLD_COORD) {
                    return Err(format!(
                        "hull #{hull_idx}: vertex {r} exceeds Source coordinate bounds {src:?}"
                    ));
                }
                bounds.expand(src);
                let idx = verts.len();
                verts.push(src);
                raw_to_local.insert(r, idx);
                idx
            };
            local_tri[e] = li;
        }
        tris.push(local_tri);
    }

    if verts.len() < 4 {
        return Err(format!(
            "hull #{hull_idx}: fewer than 4 unique vertices ({})",
            verts.len()
        ));
    }
    if !bounds.is_valid() || bounds.max_extent() < 1e-4 {
        return Err(format!("hull #{hull_idx}: degenerate bounds"));
    }

    // 1. Closed orientable 2-manifold check on directed edges
    let mut directed_edges: HashSet<(usize, usize)> = HashSet::with_capacity(tris.len() * 3);
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for &[a, b, c] in &tris {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if !directed_edges.insert((u, v)) {
                return Err(format!(
                    "hull #{hull_idx}: duplicate directed edge ({u} -> {v}); non-manifold or inconsistent winding"
                ));
            }
            adj[u].push(v);
            adj[v].push(u);
        }
    }
    for &(u, v) in &directed_edges {
        if !directed_edges.contains(&(v, u)) {
            return Err(format!(
                "hull #{hull_idx}: open boundary edge ({u} -> {v}); hull is not closed"
            ));
        }
    }

    // 2. Single connected component check
    let mut visited = vec![false; verts.len()];
    let mut queue = VecDeque::new();
    visited[0] = true;
    queue.push_back(0usize);
    let mut visited_count = 0usize;
    while let Some(u) = queue.pop_front() {
        visited_count += 1;
        for &w in &adj[u] {
            if !visited[w] {
                visited[w] = true;
                queue.push_back(w);
            }
        }
    }
    if visited_count != verts.len() {
        return Err(format!(
            "hull #{hull_idx}: disconnected shell ({visited_count}/{} vertices reachable)",
            verts.len()
        ));
    }

    // 3. Centroid and signed volume -> enforce outward CCW winding
    let inv_n = 1.0 / (verts.len() as f64);
    let mut centroid = [0.0_f64; 3];
    for p in &verts {
        centroid[0] += p[0] * inv_n;
        centroid[1] += p[1] * inv_n;
        centroid[2] += p[2] * inv_n;
    }

    let mut signed_vol6 = 0.0_f64;
    for &[a, b, c] in &tris {
        let pa = sub3(verts[a], centroid);
        let pb = sub3(verts[b], centroid);
        let pc = sub3(verts[c], centroid);
        signed_vol6 += dot3(pa, cross3(pb, pc));
    }
    if !signed_vol6.is_finite() || signed_vol6.abs() < 1e-5 {
        return Err(format!(
            "hull #{hull_idx}: degenerate near-zero volume ({:.6})",
            signed_vol6 / 6.0
        ));
    }

    let was_flipped = signed_vol6 < 0.0;
    if was_flipped {
        for tri in &mut tris {
            tri.swap(1, 2);
        }
    }
    let volume = signed_vol6.abs() / 6.0;

    // 4. Verify non-degenerate faces, outward orientation against interior, convexity,
    //    and accumulate smooth outward per-vertex normals within this hull.
    let tol = bounds.max_extent() * 2e-3 + 1e-2;
    let mut accum_nrm = vec![[0.0_f64; 3]; verts.len()];

    for (ti, &[a, b, c]) in tris.iter().enumerate() {
        let pa = verts[a];
        let pb = verts[b];
        let pc = verts[c];
        let fcross = cross3(sub3(pb, pa), sub3(pc, pa));
        let Some(fnrm) = normalize3(fcross) else {
            return Err(format!(
                "hull #{hull_idx}: triangle #{ti} has zero geometric area"
            ));
        };

        // Centroid must lie behind (on the inward side of) every outward face plane
        let centroid_dist = dot3(fnrm, sub3(centroid, pa));
        if centroid_dist > tol {
            return Err(format!(
                "hull #{hull_idx}: triangle #{ti} faces inward relative to hull interior (dist={centroid_dist:.6})"
            ));
        }

        // Convexity: all vertices of this hull must lie on or behind the outward plane
        for (vi, &q) in verts.iter().enumerate() {
            let d = dot3(fnrm, sub3(q, pa));
            if d > tol {
                return Err(format!(
                    "hull #{hull_idx}: non-convex vertex #{vi} protrudes {d:.6} past triangle #{ti} plane (tol={tol:.6})"
                ));
            }
        }

        for idx in [a, b, c] {
            accum_nrm[idx][0] += fcross[0];
            accum_nrm[idx][1] += fcross[1];
            accum_nrm[idx][2] += fcross[2];
        }
    }

    let mut normals = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        let n = normalize3(accum_nrm[i])
            .or_else(|| normalize3(sub3(verts[i], centroid)))
            .ok_or_else(|| format!("hull #{hull_idx}: failed to compute outward normal for vertex #{i}"))?;
        normals.push(n);
    }

    Ok(ConvexHull {
        verts,
        normals,
        tris,
        bounds,
        volume,
        was_flipped,
    })
}

fn parse_surface_hulls(data: &[u8], surface: usize) -> Result<Vec<ConvexHull>, String> {
    if data.get(surface + 44..surface + 48) != Some(b"IVPS".as_slice()) {
        return Err("missing IVPS compact surface signature".to_owned());
    }
    let root_rel = i32_at(data, surface + 32)
        .ok_or_else(|| "missing offset_ledgetree_root".to_owned())?;
    let root = surface
        .checked_add_signed(root_rel as isize)
        .ok_or_else(|| format!("invalid ledgetree root offset {root_rel}"))?;

    let mut hulls: Vec<ConvexHull> = Vec::new();
    let mut visited_nodes: HashSet<usize> = HashSet::new();
    let mut seen_ledges: HashSet<usize> = HashSet::new();
    let mut total_points = 0usize;
    let mut stack = vec![root];
    let mut steps = 0usize;

    while let Some(node) = stack.pop() {
        steps += 1;
        if steps > 100_000 {
            return Err("PHY ledge tree exceeded traversal limit".to_owned());
        }
        if !visited_nodes.insert(node) {
            return Err(format!("cycle detected in PHY ledge tree at offset {node}"));
        }
        if node + NODE_SIZE > data.len() {
            return Err(format!(
                "PHY ledge tree node at {node} out of bounds (solid len {})",
                data.len()
            ));
        }
        let right = i32_at(data, node).unwrap();
        if right == 0 {
            let ledge_rel = i32_at(data, node + 4).unwrap();
            if ledge_rel == 0 {
                return Err(format!(
                    "leaf node at {node} has zero compact ledge offset"
                ));
            }
            let ledge = node
                .checked_add_signed(ledge_rel as isize)
                .ok_or_else(|| format!("invalid compact ledge offset {ledge_rel} at node {node}"))?;
            if seen_ledges.insert(ledge) {
                if hulls.len() >= MAX_HULLS {
                    return Err(format!(
                        "PHY exceeds maximum supported convex hull count ({MAX_HULLS})"
                    ));
                }
                let hull = decode_ledge(data, ledge, hulls.len())?;
                total_points += hull.verts.len();
                if total_points > MAX_POINTS {
                    return Err(format!(
                        "PHY exceeds maximum supported collision vertex count ({MAX_POINTS})"
                    ));
                }
                hulls.push(hull);
            }
        } else {
            let right_node = node
                .checked_add_signed(right as isize)
                .ok_or_else(|| format!("invalid right child offset {right} at node {node}"))?;
            let left_node = node
                .checked_add(NODE_SIZE)
                .ok_or_else(|| "ledge tree left child overflow".to_owned())?;
            stack.push(right_node);
            stack.push(left_node);
        }
    }

    if hulls.is_empty() {
        return Err("PHY compact surface contains zero convex hulls".to_owned());
    }
    Ok(hulls)
}

#[derive(Debug)]
enum KvToken {
    Word(String),
    LBrace,
    RBrace,
}

fn tokenize_phy_text(text: &str) -> Result<Vec<KvToken>, String> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' {
            tokens.push(KvToken::LBrace);
            i += 1;
            continue;
        }
        if b == b'}' {
            tokens.push(KvToken::RBrace);
            i += 1;
            continue;
        }
        if b == b'"' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\n' || bytes[i] == b'\r' {
                    return Err("unterminated quoted string in PHY text".to_owned());
                }
                i += 1;
            }
            if i >= bytes.len() {
                return Err("unterminated quoted string in PHY text".to_owned());
            }
            tokens.push(KvToken::Word(text[start..i].to_owned()));
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'{' | b'}' | b'"')
        {
            i += 1;
        }
        tokens.push(KvToken::Word(text[start..i].to_owned()));
    }
    Ok(tokens)
}

struct PhyTextMeta {
    surfaceprop: String,
    mass: Option<f64>,
}

fn parse_phy_text(raw: &[u8]) -> Result<PhyTextMeta, String> {
    let trimmed_nul = match raw.iter().position(|&b| b == 0) {
        Some(pos) => &raw[..pos],
        None => raw,
    };
    let text = std::str::from_utf8(trimmed_nul)
        .map_err(|_| "PHY text section is not valid UTF-8".to_owned())?
        .trim();
    if text.is_empty() {
        return Err("PHY text section is missing or empty".to_owned());
    }

    let tokens = tokenize_phy_text(text)?;
    let mut pos = 0usize;
    let mut solid_count = 0usize;
    let mut surfaceprop: Option<String> = None;
    let mut mass: Option<f64> = None;

    while pos < tokens.len() {
        let block_name = match &tokens[pos] {
            KvToken::Word(w) => w.to_ascii_lowercase(),
            _ => return Err("expected top-level block name in PHY text".to_owned()),
        };
        pos += 1;
        match tokens.get(pos) {
            Some(KvToken::LBrace) => pos += 1,
            _ => return Err(format!("expected '{{' after PHY text block {block_name:?}")),
        }

        let mut pairs: Vec<(String, String)> = Vec::new();
        let mut closed = false;
        while pos < tokens.len() {
            match &tokens[pos] {
                KvToken::RBrace => {
                    pos += 1;
                    closed = true;
                    break;
                }
                KvToken::Word(k) => {
                    let key = k.to_ascii_lowercase();
                    pos += 1;
                    match tokens.get(pos) {
                        Some(KvToken::Word(v)) => {
                            pairs.push((key, v.clone()));
                            pos += 1;
                        }
                        _ => {
                            return Err(format!(
                                "expected scalar value for key {key:?} in PHY block {block_name:?}"
                            ));
                        }
                    }
                }
                KvToken::LBrace => {
                    return Err(format!(
                        "unexpected nested block inside PHY block {block_name:?}"
                    ));
                }
            }
        }
        if !closed {
            return Err(format!("unclosed PHY text block {block_name:?}"));
        }

        match block_name.as_str() {
            "solid" => {
                solid_count += 1;
                if solid_count > 1 {
                    return Err("PHY text defines multiple solid blocks (ragdoll/multi-solid unsupported)".to_owned());
                }
                for (k, v) in pairs {
                    match k.as_str() {
                        "index" => {
                            if v.trim() != "0" {
                                return Err(format!(
                                    "PHY solid index is {v:?} (expected \"0\")"
                                ));
                            }
                        }
                        "surfaceprop" => {
                            surfaceprop = Some(validate_identifier(&v, "PHY surfaceprop")?);
                        }
                        "mass" => {
                            let m: f64 = v.trim().parse().map_err(|_| {
                                format!("invalid PHY mass value {v:?}")
                            })?;
                            if !m.is_finite() || m < 0.0 {
                                return Err(format!("invalid PHY mass {m}"));
                            }
                            mass = Some(m);
                        }
                        _ => {}
                    }
                }
            }
            "editparams" => {}
            other => {
                return Err(format!(
                    "unsupported PHY text block {other:?} (only single-solid static props are supported)"
                ));
            }
        }
    }

    if solid_count != 1 {
        return Err(format!(
            "PHY text must contain exactly 1 solid block (found {solid_count})"
        ));
    }
    let surfaceprop = surfaceprop
        .ok_or_else(|| "PHY solid block is missing required \"surfaceprop\"".to_owned())?;

    Ok(PhyTextMeta { surfaceprop, mass })
}

pub fn parse_and_validate_phy(bytes: &[u8]) -> Result<ValidatedPhy, String> {
    if bytes.len() < PHY_HEADER_SIZE + 4 {
        return Err(format!("PHY file too small ({} bytes)", bytes.len()));
    }
    let head = i32_at(bytes, 0).unwrap();
    if head != PHY_HEADER_SIZE as i32 {
        return Err(format!(
            "unsupported PHY header size {head} (expected {PHY_HEADER_SIZE})"
        ));
    }
    let solid_count = i32_at(bytes, 8).unwrap();
    if solid_count != 1 {
        return Err(format!(
            "unsupported PHY solid count {solid_count} (ragdoll/multi-solid models are rejected; only 1 solid is supported)"
        ));
    }
    let checksum = i32_at(bytes, 12).unwrap();

    let solid_size = i32_at(bytes, PHY_HEADER_SIZE).unwrap();
    if solid_size < (VPHY_HEADER_SIZE + SURFACE_SIZE) as i32 {
        return Err(format!("invalid PHY solid size {solid_size}"));
    }
    let body_start = PHY_HEADER_SIZE + 4;
    let body_end = body_start
        .checked_add(solid_size as usize)
        .ok_or_else(|| "PHY solid size overflow".to_owned())?;
    if body_end > bytes.len() {
        return Err(format!(
            "PHY solid body end {body_end} exceeds file length {}",
            bytes.len()
        ));
    }

    let data = &bytes[body_start..body_end];
    if data.get(0..4) != Some(b"VPHY".as_slice()) {
        return Err("unsupported PHY solid header (expected VPHY)".to_owned());
    }
    let vphy_ver = i16_at(data, 4).unwrap();
    if vphy_ver != 0x0100 {
        return Err(format!(
            "unsupported VPHY version 0x{:04x} (expected 0x0100)",
            vphy_ver as u16
        ));
    }
    let model_type = i16_at(data, 6).unwrap();
    if model_type != 0 {
        return Err(format!(
            "unsupported VPHY modelType {model_type} (only compact surface 0 is supported)"
        ));
    }
    let surface_size = i32_at(data, 8).unwrap();
    if surface_size < SURFACE_SIZE as i32 {
        return Err(format!("invalid VPHY surfaceSize {surface_size}"));
    }

    let hulls = parse_surface_hulls(data, VPHY_HEADER_SIZE)?;
    let mut bounds = Aabb::empty();
    let mut total_triangles = 0usize;
    for h in &hulls {
        bounds.expand(h.bounds.min);
        bounds.expand(h.bounds.max);
        total_triangles += h.tris.len();
    }
    if !bounds.is_valid() || bounds.max_extent() < 1e-4 {
        return Err("PHY collision bounds are invalid or degenerate".to_owned());
    }

    let text_meta = parse_phy_text(&bytes[body_end..])?;

    Ok(ValidatedPhy {
        checksum,
        hulls,
        bounds,
        surfaceprop: text_meta.surfaceprop,
        mass: text_meta.mass,
        total_triangles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_box_phy(half_metres: [f32; 3], checksum: i32, surfaceprop: &str) -> Vec<u8> {
        let mut s: Vec<u8> = Vec::new();
        let tris: [[u32; 3]; 12] = [
            [0, 1, 2],
            [1, 3, 2],
            [4, 6, 5],
            [5, 6, 7],
            [0, 4, 1],
            [1, 4, 5],
            [2, 3, 6],
            [3, 7, 6],
            [0, 2, 4],
            [2, 6, 4],
            [1, 5, 3],
            [3, 5, 7],
        ];
        let ledge_at = SURFACE_SIZE;
        let points_at = ledge_at + LEDGE_SIZE + tris.len() * TRI_SIZE;
        let node_at = points_at + 8 * 16;

        s.extend([0u8; SURFACE_SIZE]);
        s[32..36].copy_from_slice(&(node_at as i32).to_le_bytes());
        s[44..48].copy_from_slice(b"IVPS");

        s.extend(((points_at - ledge_at) as i32).to_le_bytes());
        s.extend(0i32.to_le_bytes());
        s.extend(0u32.to_le_bytes());
        s.extend((tris.len() as i16).to_le_bytes());
        s.extend(0i16.to_le_bytes());

        for t in tris {
            s.extend(0u32.to_le_bytes());
            for p in t {
                s.extend(p.to_le_bytes());
            }
        }
        for i in 0..8 {
            let c = |k: usize, bit: usize| if i & bit != 0 { half_metres[k] } else { -half_metres[k] };
            for v in [c(0, 1), c(1, 2), c(2, 4), 0.0] {
                s.extend(v.to_le_bytes());
            }
        }
        s.extend(0i32.to_le_bytes());
        s.extend(((ledge_at as i64 - node_at as i64) as i32).to_le_bytes());
        s.extend([0u8; NODE_SIZE - 8]);

        let mut solid = Vec::new();
        solid.extend(b"VPHY");
        solid.extend(0x0100i16.to_le_bytes());
        solid.extend(0i16.to_le_bytes());
        solid.extend((s.len() as i32).to_le_bytes());
        solid.extend([0u8; 16]);
        solid.extend(s);

        let mut out = Vec::new();
        out.extend((PHY_HEADER_SIZE as i32).to_le_bytes());
        out.extend(0i32.to_le_bytes());
        out.extend(1i32.to_le_bytes());
        out.extend(checksum.to_le_bytes());
        out.extend((solid.len() as i32).to_le_bytes());
        out.extend(solid);
        out.extend(
            format!(
                "solid {{\n\"index\" \"0\"\n\"mass\" \"25.000000\"\n\"surfaceprop\" \"{surfaceprop}\"\n}}\neditparams {{\n\"rootname\" \"\"\n\"totalmass\" \"25.000000\"\n}}\n\0"
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn decodes_valid_vphy_box_into_source_units() {
        // 0.254 m = 10 Source units, 0.508 m = 20 units, 0.762 m = 30 units
        let bytes = synthetic_box_phy([0.254, 0.508, 0.762], 0x1234_5678, "default");
        let phy = parse_and_validate_phy(&bytes).unwrap();
        assert_eq!(phy.checksum, 0x1234_5678);
        assert_eq!(phy.surfaceprop, "default");
        assert_eq!(phy.hulls.len(), 1);
        assert_eq!(phy.hulls[0].tris.len(), 12);
        assert!(phy.hulls[0].was_flipped);
        assert!(phy.hulls[0].volume > 0.0);
        // IVP (x=10, y=20, z=30) -> Source (x=10, y=30, z=-20), symmetric box => [-10..10, -30..30, -20..20]
        assert!((phy.bounds.max[0] - 10.0).abs() < 1e-3);
        assert!((phy.bounds.max[1] - 30.0).abs() < 1e-3);
        assert!((phy.bounds.max[2] - 20.0).abs() < 1e-3);
    }

    #[test]
    fn rejects_ragdoll_block_in_phy_text() {
        let mut bytes = synthetic_box_phy([0.254, 0.254, 0.254], 1, "default");
        bytes.pop(); // strip NUL
        bytes.extend(b"ragdollconstraint {\n\"parent\" \"0\"\n\"child\" \"1\"\n}\n");
        assert!(parse_and_validate_phy(&bytes).is_err());
    }
}
