use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct BearingSpec {
    pub designation: &'static str,
    pub bore_mm: f64,
    pub od_mm: f64,
    pub width_mm: f64,
    pub tapered: bool,
}

impl BearingSpec {
    pub fn rating_kn(&self) -> f64 {
        let (thick, round) = (self.od_mm - self.bore_mm, self.od_mm + self.bore_mm);
        let c = if self.tapered {
            0.033 * thick * self.width_mm * (round / thick).powf(0.75)
        } else {
            0.019 * thick.powf(1.8) * (round / thick).powf(2.0 / 3.0)
        };
        (c * 10.0).round() / 10.0
    }

    pub fn axial(&self) -> (f64, f64, f64) {
        if self.tapered { (0.4, 0.4, 1.5) } else { (0.24, 0.56, 1.8) }
    }
}

const fn bearing(designation: &'static str, bore_mm: f64, od_mm: f64, width_mm: f64, tapered: bool) -> BearingSpec {
    BearingSpec { designation, bore_mm, od_mm, width_mm, tapered }
}

pub const BEARINGS: &[BearingSpec] = &[
    bearing("6204", 20.0, 47.0, 14.0, false),
    bearing("6205", 25.0, 52.0, 15.0, false),
    bearing("6206", 30.0, 62.0, 16.0, false),
    bearing("6207", 35.0, 72.0, 17.0, false),
    bearing("6208", 40.0, 80.0, 18.0, false),
    bearing("6209", 45.0, 85.0, 19.0, false),
    bearing("6210", 50.0, 90.0, 20.0, false),
    bearing("6310", 50.0, 110.0, 27.0, false),
    bearing("6312", 60.0, 130.0, 31.0, false),
    bearing("6314", 70.0, 150.0, 35.0, false),
    bearing("6316", 80.0, 170.0, 39.0, false),
    bearing("6318", 90.0, 190.0, 43.0, false),
    bearing("6320", 100.0, 215.0, 47.0, false),
    bearing("30205", 25.0, 52.0, 16.25, true),
    bearing("30206", 30.0, 62.0, 17.25, true),
    bearing("30207", 35.0, 72.0, 18.25, true),
    bearing("30208", 40.0, 80.0, 19.75, true),
    bearing("30210", 50.0, 90.0, 21.75, true),
    bearing("30212", 60.0, 110.0, 23.75, true),
    bearing("30214", 70.0, 125.0, 26.25, true),
    bearing("30216", 80.0, 140.0, 28.25, true),
    bearing("30218", 90.0, 160.0, 32.5, true),
    bearing("30220", 100.0, 180.0, 37.0, true),
    bearing("30322", 110.0, 240.0, 54.5, true),
    bearing("30326", 130.0, 280.0, 63.75, true),
];

pub const ISO54_MODULES: &[f64] = &[1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0];

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct KeySpec {
    pub d_min: f64,
    pub d_max: f64,
    pub b: f64,
    pub h: f64,
    pub t1: f64,
    pub t2: f64,
}

pub const DIN6885_KEYS: &[KeySpec] = &[
    KeySpec { d_min: 17.0, d_max: 22.0, b: 6.0, h: 6.0, t1: 3.5, t2: 2.8 },
    KeySpec { d_min: 22.0, d_max: 30.0, b: 8.0, h: 7.0, t1: 4.0, t2: 3.3 },
    KeySpec { d_min: 30.0, d_max: 38.0, b: 10.0, h: 8.0, t1: 5.0, t2: 3.3 },
    KeySpec { d_min: 38.0, d_max: 44.0, b: 12.0, h: 8.0, t1: 5.0, t2: 3.3 },
    KeySpec { d_min: 44.0, d_max: 50.0, b: 14.0, h: 9.0, t1: 5.5, t2: 3.8 },
    KeySpec { d_min: 50.0, d_max: 58.0, b: 16.0, h: 10.0, t1: 6.0, t2: 4.3 },
    KeySpec { d_min: 58.0, d_max: 65.0, b: 18.0, h: 11.0, t1: 7.0, t2: 4.4 },
    KeySpec { d_min: 65.0, d_max: 75.0, b: 20.0, h: 12.0, t1: 7.5, t2: 4.9 },
    KeySpec { d_min: 75.0, d_max: 85.0, b: 22.0, h: 14.0, t1: 9.0, t2: 5.4 },
    KeySpec { d_min: 85.0, d_max: 95.0, b: 25.0, h: 14.0, t1: 9.0, t2: 5.4 },
    KeySpec { d_min: 95.0, d_max: 110.0, b: 28.0, h: 16.0, t1: 10.0, t2: 6.4 },
    KeySpec { d_min: 110.0, d_max: 140.0, b: 32.0, h: 18.0, t1: 11.0, t2: 7.4 },
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RingSpec {
    pub d_nom: f64,
    pub d2: f64,
    pub m: f64,
}

pub const DIN471_GROOVES: &[(f64, f64, f64)] = &[
    (20.0, 19.0, 1.3),
    (25.0, 23.9, 1.3),
    (30.0, 28.6, 1.6),
    (35.0, 33.0, 1.6),
    (40.0, 37.5, 1.85),
    (45.0, 42.5, 1.85),
    (50.0, 47.0, 2.15),
    (60.0, 57.0, 2.15),
    (70.0, 67.0, 2.65),
    (80.0, 76.5, 2.65),
    (90.0, 86.5, 3.15),
    (100.0, 96.5, 3.15),
    (110.0, 106.0, 4.15),
    (130.0, 126.0, 4.15),
];

pub fn din471_ring(shaft_d: f64) -> Option<RingSpec> {
    let g = DIN471_GROOVES.iter().find(|g| (g.0 - shaft_d).abs() < 1e-6)?;
    Some(RingSpec { d_nom: g.0, d2: g.1, m: g.2 })
}

pub fn iso273_medium_hole(bolt_m: u8) -> Result<f64> {
    match bolt_m {
        6 => Ok(6.6),
        8 => Ok(9.0),
        10 => Ok(11.0),
        12 => Ok(13.5),
        16 => Ok(17.5),
        20 => Ok(22.0),
        24 => Ok(26.0),
        30 => Ok(33.0),
        _ => Err(Error::StandardLookup(format!("ISO 273 bolt M{bolt_m}"))),
    }
}

pub fn din6885_key(shaft_d: f64) -> Result<KeySpec> {
    DIN6885_KEYS
        .iter()
        .copied()
        .find(|k| shaft_d > k.d_min && shaft_d <= k.d_max)
        .or_else(|| if shaft_d <= 17.0 { DIN6885_KEYS.first().copied() } else { DIN6885_KEYS.last().copied() })
        .ok_or_else(|| Error::StandardLookup(format!("DIN 6885 d={shaft_d}")))
}

pub fn iso281_l10h(b: BearingSpec, fr_kn: f64, fa_kn: f64, rpm: f64) -> f64 {
    let p_exp = if b.tapered { 10.0 / 3.0 } else { 3.0 };
    let ratio = if fr_kn > 1e-6 { fa_kn / fr_kn } else { 0.0 };
    let (e, x, y) = b.axial();
    let eq_p = if ratio <= e { fr_kn } else { x * fr_kn + y * fa_kn };
    let l10_rev_m = (b.rating_kn() / eq_p.max(0.05)).powf(p_exp);
    (l10_rev_m * 1.0e6) / (60.0 * rpm.max(1.0))
}

pub fn select_bearing(min_bore_mm: f64, fr_kn: f64, fa_kn: f64, rpm: f64, req_lh: f64) -> BearingSpec {
    let prefer_tapered = fr_kn > 1e-6 && (fa_kn / fr_kn) > 0.28;
    for &b in BEARINGS {
        if b.bore_mm + 1e-6 < min_bore_mm {
            continue;
        }
        if prefer_tapered && !b.tapered {
            continue;
        }
        if iso281_l10h(b, fr_kn, fa_kn, rpm) >= req_lh {
            return b;
        }
    }
    BEARINGS
        .iter()
        .copied()
        .filter(|b| b.bore_mm + 1e-6 >= min_bore_mm)
        .max_by(|a, b| a.rating_kn().total_cmp(&b.rating_kn()))
        .unwrap_or(BEARINGS[BEARINGS.len() - 1])
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BinaryShimPack {
    pub nominal_gap_mm: f64,
    pub stack_tol_half_mm: f64,
    pub shims_mm: Vec<f64>,
    pub shim_total_mm: f64,
    pub endplay_min_mm: f64,
    pub endplay_max_mm: f64,
}

pub fn solve_binary_shim_pack(
    nominal_gap_mm: f64,
    stack_tol_half_mm: f64,
    target_min_mm: f64,
    target_max_mm: f64,
) -> BinaryShimPack {
    let target_mid = 0.5 * (target_min_mm + target_max_mm);
    let desired_shim = (nominal_gap_mm - target_mid).max(0.0);
    let tenths = (desired_shim * 10.0).round() as u32;
    let mut rem = tenths;
    let mut shims = Vec::new();
    for &den in &[8u32, 4, 2, 1] {
        while rem >= den {
            shims.push(f64::from(den) / 10.0);
            rem -= den;
        }
    }
    let shim_total: f64 = shims.iter().sum();
    let mean_endplay = nominal_gap_mm - shim_total;
    BinaryShimPack {
        nominal_gap_mm,
        stack_tol_half_mm,
        shims_mm: shims,
        shim_total_mm: (shim_total * 1000.0).round() / 1000.0,
        endplay_min_mm: ((mean_endplay - stack_tol_half_mm) * 1000.0).round() / 1000.0,
        endplay_max_mm: ((mean_endplay + stack_tol_half_mm) * 1000.0).round() / 1000.0,
    }
}

pub fn gear_ok(torque_nm: f64, module_mm: f64, face_width_mm: f64, z_pinion: u32) -> bool {
    if !torque_nm.is_finite()
        || !module_mm.is_finite()
        || !face_width_mm.is_finite()
        || torque_nm < 0.0
        || module_mm <= 0.0
        || face_width_mm <= 0.0
        || z_pinion < 12
    {
        return false;
    }
    let z = f64::from(z_pinion);
    let d1_mm = module_mm * z;
    let ft_n = (2000.0 * torque_nm) / d1_mm;

    let k_bend = 1.50;
    let k_cont = 1.40;
    let y_fs = 3.8 + 12.0 / z;
    let sigma_f_mpa = (ft_n / (face_width_mm * module_mm)) * y_fs * k_bend;

    let z_factor = 2.495 * 189.8 * 0.88;
    let u_term = 1.4;
    let sigma_h_mpa = z_factor * ((ft_n / (d1_mm * face_width_mm)) * u_term * k_cont).sqrt();

    sigma_f_mpa <= 430.0 && sigma_h_mpa <= 1350.0
}

pub fn din6885_key_ok(torque_nm: f64, shaft_d_mm: f64, key_len_mm: f64) -> bool {
    if !torque_nm.is_finite()
        || !shaft_d_mm.is_finite()
        || !key_len_mm.is_finite()
        || torque_nm < 0.0
        || shaft_d_mm <= 0.0
        || key_len_mm <= 0.0
    {
        return false;
    }
    let Ok(key) = din6885_key(shaft_d_mm) else {
        return false;
    };
    let l_eff = key_len_mm - key.b;
    if l_eff <= 0.0 {
        return false;
    }
    let ft_n = (2000.0 * torque_nm) / shaft_d_mm;
    let crush_mpa = ft_n / (l_eff * key.t2);
    let shear_mpa = ft_n / (l_eff * key.b);
    crush_mpa <= 150.0 && shear_mpa <= 90.0
}

pub fn thermal_oil_ok(total_loss_kw: f64, housing_area_m2: f64, ambient_c: f64, max_oil_c: f64) -> bool {
    if !total_loss_kw.is_finite()
        || !housing_area_m2.is_finite()
        || !ambient_c.is_finite()
        || !max_oil_c.is_finite()
        || total_loss_kw < 0.0
        || housing_area_m2 <= 0.0
        || max_oil_c <= ambient_c
    {
        return false;
    }
    const H_W_M2K: f64 = 20.0;
    let oil_temp_c = ambient_c + (total_loss_kw * 1000.0) / (H_W_M2K * housing_area_m2);
    oil_temp_c <= max_oil_c
}
