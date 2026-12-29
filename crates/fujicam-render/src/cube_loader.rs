use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LutError {
    #[error("Impossibile leggere il file LUT .cube: {0}")]
    Io(#[from] std::io::Error),

    #[error("Formato file .cube non valido: {0}")]
    Parse(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LutPresetInfo {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
}

/// 3D Color Lookup Table stored in RGBA8Unorm format (`size * size * size * 4` bytes, R fastest, then G, then B).
#[derive(Debug, Clone)]
pub struct Lut3D {
    pub title: String,
    pub size: u32,
    pub rgba_data: Vec<u8>,
}

impl Lut3D {
    /// Neutral 17x17x17 identity 3D LUT.
    pub fn identity(size: u32) -> Self {
        Self::from_fn("Identity Neutral", size, |r, g, b| [r, g, b])
    }

    /// Procedurally constructs a 3D LUT of size `N^3` using a color transform closure `[0,1]^3 -> [0,1]^3`.
    pub fn from_fn<F>(title: &str, size: u32, mut transform: F) -> Self
    where
        F: FnMut(f32, f32, f32) -> [f32; 3],
    {
        let n = size.clamp(2, 65);
        let denom = (n - 1) as f32;
        let mut rgba_data = Vec::with_capacity((n * n * n * 4) as usize);

        for b_i in 0..n {
            let b = b_i as f32 / denom;
            for g_i in 0..n {
                let g = g_i as f32 / denom;
                for r_i in 0..n {
                    let r = r_i as f32 / denom;
                    let [ro, go, bo] = transform(r, g, b);
                    rgba_data.push((ro.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                    rgba_data.push((go.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                    rgba_data.push((bo.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                    rgba_data.push(255);
                }
            }
        }

        Self {
            title: title.to_string(),
            size: n,
            rgba_data,
        }
    }

    /// Parses a standard Adobe / DaVinci Resolve `.cube` 3D LUT file.
    pub fn parse_cube_str(contents: &str) -> Result<Self, LutError> {
        let mut title = String::from("Custom .cube LUT");
        let mut size: Option<u32> = None;
        let mut domain_min = [0.0f32; 3];
        let mut domain_max = [1.0f32; 3];
        let mut rgb_triplets: Vec<[f32; 3]> = Vec::new();

        for (line_idx, raw_line) in contents.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("TITLE") {
                title = rest.trim().trim_matches('"').to_string();
                continue;
            }
            if let Some(rest) = line.strip_prefix("LUT_3D_SIZE") {
                let parsed: u32 = rest.trim().parse().map_err(|_| {
                    LutError::Parse(format!("LUT_3D_SIZE non valido alla riga {}", line_idx + 1))
                })?;
                if !(2..=129).contains(&parsed) {
                    return Err(LutError::Parse(format!(
                        "Dimensione LUT_3D_SIZE fuori range (2..129): {parsed}"
                    )));
                }
                size = Some(parsed);
                rgb_triplets.reserve((parsed * parsed * parsed) as usize);
                continue;
            }
            if let Some(rest) = line.strip_prefix("DOMAIN_MIN") {
                domain_min = parse_vec3(rest, line_idx + 1)?;
                continue;
            }
            if let Some(rest) = line.strip_prefix("DOMAIN_MAX") {
                domain_max = parse_vec3(rest, line_idx + 1)?;
                continue;
            }
            if line.starts_with("LUT_1D_SIZE") || line.starts_with("LUT_3D_INPUT_RANGE") {
                continue;
            }

            let triplet = parse_vec3(line, line_idx + 1)?;
            rgb_triplets.push(triplet);
        }

        let n = size.ok_or_else(|| LutError::Parse("Header LUT_3D_SIZE mancante".into()))?;
        let expected = (n * n * n) as usize;
        if rgb_triplets.len() != expected {
            return Err(LutError::Parse(format!(
                "Attese {expected} righe RGB per LUT {n}x{n}x{n}, trovate {}",
                rgb_triplets.len()
            )));
        }

        let span = [
            (domain_max[0] - domain_min[0]).max(1e-5),
            (domain_max[1] - domain_min[1]).max(1e-5),
            (domain_max[2] - domain_min[2]).max(1e-5),
        ];

        let mut rgba_data = Vec::with_capacity(expected * 4);
        for [r, g, b] in rgb_triplets {
            let rn = ((r - domain_min[0]) / span[0]).clamp(0.0, 1.0);
            let gn = ((g - domain_min[1]) / span[1]).clamp(0.0, 1.0);
            let bn = ((b - domain_min[2]) / span[2]).clamp(0.0, 1.0);
            rgba_data.push((rn * 255.0 + 0.5) as u8);
            rgba_data.push((gn * 255.0 + 0.5) as u8);
            rgba_data.push((bn * 255.0 + 0.5) as u8);
            rgba_data.push(255);
        }

        Ok(Self {
            title,
            size: n,
            rgba_data,
        })
    }

    pub fn load_cube_file(path: impl AsRef<Path>) -> Result<Self, LutError> {
        let content = std::fs::read_to_string(path)?;
        Self::parse_cube_str(&content)
    }

    /// Exports this 3D LUT in standard `.cube` text format.
    pub fn to_cube_string(&self) -> String {
        let mut out = format!(
            "# Generated by FujiCam Studio\nTITLE \"{}\"\nLUT_3D_SIZE {}\nDOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n",
            self.title, self.size
        );
        for px in self.rgba_data.as_chunks::<4>().0 {
            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            out.push_str(&format!("{r:.6} {g:.6} {b:.6}\n"));
        }
        out
    }
}

fn parse_vec3(s: &str, line_no: usize) -> Result<[f32; 3], LutError> {
    let mut parts = s.split_whitespace();
    let a: f32 = parts
        .next()
        .ok_or_else(|| LutError::Parse(format!("Valore R mancante alla riga {line_no}")))?
        .parse()
        .map_err(|_| LutError::Parse(format!("Float R non valido alla riga {line_no}")))?;
    let b: f32 = parts
        .next()
        .ok_or_else(|| LutError::Parse(format!("Valore G mancante alla riga {line_no}")))?
        .parse()
        .map_err(|_| LutError::Parse(format!("Float G non valido alla riga {line_no}")))?;
    let c: f32 = parts
        .next()
        .ok_or_else(|| LutError::Parse(format!("Valore B mancante alla riga {line_no}")))?
        .parse()
        .map_err(|_| LutError::Parse(format!("Float B non valido alla riga {line_no}")))?;
    Ok([a, b, c])
}

fn smooth_scurve(x: f32, contrast: f32) -> f32 {
    let c = x.clamp(0.0, 1.0) - 0.5;
    (0.5 + c * contrast / (1.0 + (contrast - 1.0) * (c.abs() * 1.6))).clamp(0.0, 1.0)
}

pub fn builtin_lut_catalog() -> Vec<LutPresetInfo> {
    vec![
        LutPresetInfo {
            id: "none".into(),
            name: "Neutral (Sensore Puro)".into(),
            category: "Standard".into(),
            description: "Nessuna LUT applicata; mantiene la resa nativa della fotocamera.".into(),
        },
        LutPresetInfo {
            id: "reala_ace".into(),
            name: "REALA ACE (X100VI / GFX100 II)".into(),
            category: "X-Trans V / New".into(),
            description: "Colori fedeli e puliti, incarnati naturali, ombre decise e alte luci ariose dai nuovi corpi Fuji.".into(),
        },
        LutPresetInfo {
            id: "nostalgic_neg".into(),
            name: "Nostalgic Neg Amber (X-T5 / X100VI)".into(),
            category: "X-Trans V / New".into(),
            description: "Alte luci dorate anni '70 con ombre morbide e calda profondità cromatica.".into(),
        },
        LutPresetInfo {
            id: "eterna_bleach_bypass".into(),
            name: "Eterna Bleach Bypass".into(),
            category: "Cinema".into(),
            description: "Bassissima saturazione, contrasto drammatico e ombre argentee da pellicola non sbiancata.".into(),
        },
        LutPresetInfo {
            id: "classic_neg".into(),
            name: "Classic Neg (Superia Look)".into(),
            category: "Fujifilm Heritage".into(),
            description: "Ombre verde-ciano fredde, mezzitoni caldi ambrati e contrasto deciso (assente su X-T30 Gen 1).".into(),
        },
        LutPresetInfo {
            id: "classic_chrome".into(),
            name: "Classic Chrome Reportage".into(),
            category: "Fujifilm Heritage".into(),
            description: "Cieli desaturati profondi, ombre ricche e incarnati editoriali sobri.".into(),
        },
        LutPresetInfo {
            id: "eterna_cinema".into(),
            name: "Eterna Cinema Studio".into(),
            category: "Cinema".into(),
            description: "Roll-off morbido sulle alte luci e ombre cinematografiche ideali per call lunghe.".into(),
        },
        LutPresetInfo {
            id: "flog2_rec709".into(),
            name: "F-Log2 Cinema Base (X-H2S / X-T5)".into(),
            category: "Cinema".into(),
            description: "Curva morbida da cinema con neri profondi controllati e spalla delicata sulle luci.".into(),
        },
        LutPresetInfo {
            id: "provia_std".into(),
            name: "PROVIA / Standard".into(),
            category: "Fujifilm Classic".into(),
            description: "Resa equilibrata da diapositiva professionale con contrasto neutro-brillante.".into(),
        },
        LutPresetInfo {
            id: "velvia_vivid".into(),
            name: "Velvia / Vivid".into(),
            category: "Fujifilm Classic".into(),
            description: "Saturazione intensa su verdi, blu e rossi con ombre profonde e micro-contrasto deciso.".into(),
        },
        LutPresetInfo {
            id: "astia_soft".into(),
            name: "ASTIA / Soft Portrait".into(),
            category: "Portrait / Studio".into(),
            description: "Incarnati luminosi e morbide transizioni tonali, ottima per webcam e interviste.".into(),
        },
        LutPresetInfo {
            id: "pro_neg_hi".into(),
            name: "PRO Neg. Hi Studio".into(),
            category: "Portrait / Studio".into(),
            description: "Contrasto da ritratto in studio con incarnati puliti e luci ben scolpite.".into(),
        },
        LutPresetInfo {
            id: "pro_neg_std".into(),
            name: "PRO Neg. Std Soft".into(),
            category: "Portrait / Studio".into(),
            description: "Basso contrasto e ampia latitudine sulle ombre per grading naturale in studio.".into(),
        },
        LutPresetInfo {
            id: "acros_punch".into(),
            name: "Acros + Red Filter B&W".into(),
            category: "Monochrome".into(),
            description: "Bianco e nero ad alto micro-contrasto ispirato a Neopan Acros 100 + filtro rosso.".into(),
        },
        LutPresetInfo {
            id: "acros_ye".into(),
            name: "Acros + Yellow Filter B&W".into(),
            category: "Monochrome".into(),
            description: "Bianco e nero bilanciato con leggera profondità sui cieli e incarnati naturali.".into(),
        },
        LutPresetInfo {
            id: "acros_g".into(),
            name: "Acros + Green Filter B&W".into(),
            category: "Monochrome".into(),
            description: "Bianco e nero cinematografico con incarnati scolpiti e toni verdi più chiari.".into(),
        },
        LutPresetInfo {
            id: "sepia_warm".into(),
            name: "Sepia Heritage".into(),
            category: "Monochrome".into(),
            description: "Monocromatico caldo da stampa d'archivio virata argento-sepia.".into(),
        },
    ]
}

/// Builds one of the built-in 33x33x33 Fujifilm-inspired 3D LUTs, or loads a `.cube` file path.
pub fn resolve_lut_by_id_or_path(id_or_path: &str) -> Result<Lut3D, LutError> {
    match id_or_path {
        "" | "none" => Ok(Lut3D::identity(17)),
        "reala_ace" => Ok(Lut3D::from_fn("REALA ACE", 33, |r, g, b| {
            // Faithful natural skin tones + crisp deep shadows + clean open highlights
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let sh_w = (1.0 - lum).powi(2);
            let hi_w = lum.powi(2);
            let mut ro = smooth_scurve(r, 1.18) - sh_w * 0.012 + hi_w * 0.008;
            let mut go = smooth_scurve(g, 1.17) - sh_w * 0.006 + hi_w * 0.005;
            let mut bo = smooth_scurve(b, 1.16) + sh_w * 0.008 + hi_w * 0.010;
            let l2 = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            // Clean slightly restrained chroma in highlights, natural mids
            let sat = 0.96 - hi_w * 0.06;
            ro = l2 + (ro - l2) * sat;
            go = l2 + (go - l2) * sat;
            bo = l2 + (bo - l2) * sat;
            [ro, go, bo]
        })),
        "eterna_bleach_bypass" => Ok(Lut3D::from_fn("Eterna Bleach Bypass", 33, |r, g, b| {
            // Dramatic silver-retention contrast + heavily desaturated cool-slate palette
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let sh_w = (1.0 - lum).powi(2);
            let ro = smooth_scurve(r, 1.48) - sh_w * 0.025;
            let go = smooth_scurve(g, 1.46) - sh_w * 0.010;
            let bo = smooth_scurve(b, 1.42) + sh_w * 0.018;
            let l2 = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                l2 + (ro - l2) * 0.42,
                l2 + (go - l2) * 0.44,
                l2 + (bo - l2) * 0.46,
            ]
        })),
        "classic_neg" => Ok(Lut3D::from_fn("Classic Neg (Superia)", 33, |r, g, b| {
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let shadow_w = (1.0 - lum).powi(2);
            let mid_w = 4.0 * lum * (1.0 - lum);
            // Cool cyan-emerald shadows + warm copper-amber midtones + punchy contrast
            let mut ro = smooth_scurve(r, 1.24) + mid_w * 0.045 - shadow_w * 0.025;
            let mut go = smooth_scurve(g, 1.18) + shadow_w * 0.015 + mid_w * 0.010;
            let mut bo = smooth_scurve(b, 1.15) + shadow_w * 0.032 - mid_w * 0.030;
            // Subtle selective saturation matrix
            let l2 = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            ro = l2 + (ro - l2) * 0.94;
            go = l2 + (go - l2) * 0.90;
            bo = l2 + (bo - l2) * 0.92;
            [ro, go, bo]
        })),
        "classic_chrome" => Ok(Lut3D::from_fn("Classic Chrome Reportage", 33, |r, g, b| {
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let ro = smooth_scurve(r, 1.16) * 0.98 + 0.01;
            let go = smooth_scurve(g, 1.16);
            let bo = smooth_scurve(b, 1.12) * 0.95;
            let l2 = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            let sat = 0.80 + 0.08 * (1.0 - lum);
            [
                l2 + (ro - l2) * sat,
                l2 + (go - l2) * sat,
                l2 + (bo - l2) * sat,
            ]
        })),
        "eterna_cinema" => Ok(Lut3D::from_fn("Eterna Cinema Studio", 33, |r, g, b| {
            // Lifted black point + soft highlight shoulder + gentle 82% saturation
            let lift = |v: f32| {
                let lifted = 0.035 + v * 0.93;
                lifted / (1.0 + 0.08 * lifted * lifted)
            };
            let ro = lift(r);
            let go = lift(g);
            let bo = lift(b) + (1.0 - g) * 0.012;
            let lum = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                lum + (ro - lum) * 0.82,
                lum + (go - lum) * 0.82,
                lum + (bo - lum) * 0.84,
            ]
        })),
        "flog2_rec709" => Ok(Lut3D::from_fn("F-Log2 Cinema Base", 33, |r, g, b| {
            // Soft cinema S-curve with gentle shadow toe & highlight roll-off
            let curve = |v: f32| {
                let c = smooth_scurve(v, 1.14);
                (0.018 + c * 0.96) / (1.0 + 0.06 * c * c)
            };
            let ro = curve(r);
            let go = curve(g);
            let bo = curve(b);
            let lum = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                lum + (ro - lum) * 0.92,
                lum + (go - lum) * 0.92,
                lum + (bo - lum) * 0.94,
            ]
        })),
        "nostalgic_neg" => Ok(Lut3D::from_fn("Nostalgic Neg Amber", 33, |r, g, b| {
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let hi_w = lum.powi(2);
            let ro = smooth_scurve(r, 1.12) + hi_w * 0.055 + 0.015;
            let go = smooth_scurve(g, 1.10) + hi_w * 0.025 + 0.005;
            let bo = smooth_scurve(b, 1.08) - hi_w * 0.048;
            [ro, go, bo]
        })),
        "provia_std" => Ok(Lut3D::from_fn("PROVIA Standard", 33, |r, g, b| {
            let ro = smooth_scurve(r, 1.10);
            let go = smooth_scurve(g, 1.10);
            let bo = smooth_scurve(b, 1.11);
            let lum = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                lum + (ro - lum) * 1.06,
                lum + (go - lum) * 1.05,
                lum + (bo - lum) * 1.08,
            ]
        })),
        "velvia_vivid" => Ok(Lut3D::from_fn("Velvia Vivid", 33, |r, g, b| {
            let ro = smooth_scurve(r, 1.26);
            let go = smooth_scurve(g, 1.26);
            let bo = smooth_scurve(b, 1.28);
            let lum = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                lum + (ro - lum) * 1.26,
                lum + (go - lum) * 1.22,
                lum + (bo - lum) * 1.28,
            ]
        })),
        "astia_soft" => Ok(Lut3D::from_fn("ASTIA Soft", 33, |r, g, b| {
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let mid_w = 4.0 * lum * (1.0 - lum);
            let ro = smooth_scurve(r, 1.06) + mid_w * 0.015;
            let go = smooth_scurve(g, 1.06) + mid_w * 0.005;
            let bo = smooth_scurve(b, 1.06) + mid_w * 0.010;
            let l2 = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                l2 + (ro - l2) * 1.08,
                l2 + (go - l2) * 1.04,
                l2 + (bo - l2) * 1.12,
            ]
        })),
        "pro_neg_hi" => Ok(Lut3D::from_fn("PRO Neg. Hi", 33, |r, g, b| {
            let ro = smooth_scurve(r, 1.16) + 0.006;
            let go = smooth_scurve(g, 1.15);
            let bo = smooth_scurve(b, 1.14) - 0.005;
            let lum = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                lum + (ro - lum) * 0.90,
                lum + (go - lum) * 0.88,
                lum + (bo - lum) * 0.88,
            ]
        })),
        "pro_neg_std" => Ok(Lut3D::from_fn("PRO Neg. Std", 33, |r, g, b| {
            let lift = |v: f32| 0.022 + smooth_scurve(v, 0.98) * 0.96;
            let ro = lift(r);
            let go = lift(g);
            let bo = lift(b);
            let lum = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
            [
                lum + (ro - lum) * 0.86,
                lum + (go - lum) * 0.86,
                lum + (bo - lum) * 0.86,
            ]
        })),
        "acros_punch" => Ok(Lut3D::from_fn("Acros + Red Filter", 33, |r, g, b| {
            // Red-filtered monochrome weights (enhances skin luminosity & dramatic contrast)
            let mono = (0.38 * r + 0.52 * g + 0.10 * b).clamp(0.0, 1.0);
            let silver = smooth_scurve(mono, 1.32);
            [silver * 1.005, silver, silver * 0.992]
        })),
        "acros_ye" => Ok(Lut3D::from_fn("Acros + Yellow Filter", 33, |r, g, b| {
            let mono = (0.30 * r + 0.58 * g + 0.12 * b).clamp(0.0, 1.0);
            let silver = smooth_scurve(mono, 1.24);
            [silver * 1.004, silver, silver * 0.994]
        })),
        "acros_g" => Ok(Lut3D::from_fn("Acros + Green Filter", 33, |r, g, b| {
            let mono = (0.18 * r + 0.70 * g + 0.12 * b).clamp(0.0, 1.0);
            let silver = smooth_scurve(mono, 1.26);
            [silver * 1.003, silver, silver * 0.995]
        })),
        "sepia_warm" => Ok(Lut3D::from_fn("Sepia Heritage", 33, |r, g, b| {
            let mono = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
            let t = smooth_scurve(mono, 1.12);
            [
                (t * 1.08 + 0.025).clamp(0.0, 1.0),
                (t * 0.95 + 0.010).clamp(0.0, 1.0),
                (t * 0.78).clamp(0.0, 1.0),
            ]
        })),
        custom_path => Lut3D::load_cube_file(custom_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_cube_lut_parser() {
        let lut = resolve_lut_by_id_or_path("classic_neg").expect("build classic_neg");
        assert_eq!(lut.size, 33);
        assert_eq!(lut.rgba_data.len(), 33 * 33 * 33 * 4);

        let small = Lut3D::from_fn("TestInvert", 5, |r, g, b| [1.0 - r, 1.0 - g, 1.0 - b]);
        let cube_txt = small.to_cube_string();
        let parsed = Lut3D::parse_cube_str(&cube_txt).expect("parse .cube");
        assert_eq!(parsed.title, "TestInvert");
        assert_eq!(parsed.size, 5);
        assert_eq!(parsed.rgba_data, small.rgba_data);
    }

    #[test]
    fn parse_cube_missing_size_header() {
        let err = Lut3D::parse_cube_str("TITLE \"NoSize\"\n0.0 0.0 0.0\n").unwrap_err();
        match err {
            LutError::Parse(msg) => assert!(msg.contains("LUT_3D_SIZE"), "got: {msg}"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn parse_cube_invalid_and_out_of_range_size() {
        for bad in ["abc", "1", "130", "0", "-3"] {
            let txt = format!("LUT_3D_SIZE {bad}\n");
            let err = Lut3D::parse_cube_str(&txt).unwrap_err();
            match err {
                LutError::Parse(msg) => assert!(msg.contains("LUT_3D_SIZE"), "for {bad}, got: {msg}"),
                other => panic!("unexpected error for {bad}: {other:?}"),
            }
        }
    }

    #[test]
    fn parse_cube_wrong_row_count() {
        let too_few = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n";
        let err = Lut3D::parse_cube_str(too_few).unwrap_err();
        match err {
            LutError::Parse(msg) => {
                assert!(msg.contains("8") && msg.contains("2"), "got: {msg}");
            }
            other => panic!("unexpected error: {other:?}"),
        }

        let too_many = "LUT_3D_SIZE 2\n".to_string() + &"0 0 0\n".repeat(9);
        let err = Lut3D::parse_cube_str(&too_many).unwrap_err();
        match err {
            LutError::Parse(msg) => {
                assert!(msg.contains("8") && msg.contains("9"), "got: {msg}");
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn parse_cube_title_crlf_comments_and_ignored_headers() {
        let rows = [
            "0.0 0.0 0.0",
            "1.0 0.0 0.0",
            "0.0 1.0 0.0",
            "1.0 1.0 0.0",
            "0.0 0.0 1.0",
            "1.0 0.0 1.0",
            "0.0 1.0 1.0",
            "1.0 1.0 1.0",
        ]
        .join("\r\n");

        let with_quotes = format!(
            "# comment\r\n\r\nTITLE \"Quoted Look\"\r\nLUT_1D_SIZE 1024\r\nLUT_3D_INPUT_RANGE 0.0 1.0\r\nLUT_3D_SIZE 2\r\n{rows}\r\n"
        );
        let lut = Lut3D::parse_cube_str(&with_quotes).expect("parse CRLF quoted");
        assert_eq!(lut.title, "Quoted Look");
        assert_eq!(lut.size, 2);
        assert_eq!(lut.rgba_data.len(), 8 * 4);

        let unquoted = format!("TITLE Unquoted Look\r\nLUT_3D_SIZE 2\r\n{rows}\r\n");
        let lut2 = Lut3D::parse_cube_str(&unquoted).expect("parse unquoted");
        assert_eq!(lut2.title, "Unquoted Look");
    }

    #[test]
    fn parse_cube_malformed_rgb_row_reports_line_number() {
        let missing_channel = "LUT_3D_SIZE 2\n0.0 0.5\n";
        let err = Lut3D::parse_cube_str(missing_channel).unwrap_err();
        match err {
            LutError::Parse(msg) => assert!(msg.contains("riga 2"), "got: {msg}"),
            other => panic!("unexpected error: {other:?}"),
        }

        let bad_float = "LUT_3D_SIZE 2\n0.0 nope 1.0\n";
        let err = Lut3D::parse_cube_str(bad_float).unwrap_err();
        match err {
            LutError::Parse(msg) => assert!(msg.contains("riga 2"), "got: {msg}"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn parse_cube_domain_min_max_and_malformed_vectors() {
        let scaled = "\
LUT_3D_SIZE 2
DOMAIN_MIN 0.0 0.0 0.0
DOMAIN_MAX 2.0 2.0 2.0
0.0 0.0 0.0
2.0 0.0 0.0
0.0 2.0 0.0
2.0 2.0 0.0
0.0 0.0 2.0
2.0 0.0 2.0
0.0 2.0 2.0
2.0 2.0 2.0
";
        let lut = Lut3D::parse_cube_str(scaled).expect("parse scaled domain");
        // Second entry (2,0,0) normalized against max 2.0 -> red 255, green 0, blue 0
        assert_eq!(&lut.rgba_data[4..8], &[255, 0, 0, 255]);
        // Last entry (2,2,2) -> white
        assert_eq!(&lut.rgba_data[28..32], &[255, 255, 255, 255]);

        let bad_domain = "DOMAIN_MIN 0.0 0.0\nLUT_3D_SIZE 2\n";
        let err = Lut3D::parse_cube_str(bad_domain).unwrap_err();
        match err {
            LutError::Parse(msg) => assert!(msg.contains("riga 1"), "got: {msg}"),
            other => panic!("unexpected error: {other:?}"),
        }
    }
}
