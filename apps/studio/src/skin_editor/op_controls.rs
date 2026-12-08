//! The settings of each kind of edit.
use super::*;

/// The settings of one edit; true when something changed. `hd`: the picture is an @2x one (a resize keeps it an even size, so its 1x
/// is exactly half).
#[allow(clippy::too_many_arguments)]
pub(super) fn op_controls(ui: &mut Ui, bufs: &mut HashMap<String, String>, op: &mut Op, i: usize, (iw, ih): (usize, usize), keep_aspect: &mut bool, hd: bool) -> bool {
    let mut ch = false;
    match op {
        Op::Resize { w, h, mode } => {
            th::switch_row(ui, &format!("ka{i}"), "Keep aspect ratio", keep_aspect);
            if let Some(v) = num_row(ui, bufs, &format!("rw{i}"), "Width (px)", *w) {
                if v > 0 {
                    *w = v.min(16384);
                    if *keep_aspect {
                        *h = ((*w as f64 * ih as f64 / iw.max(1) as f64).round() as usize).clamp(1, 16384);
                        bufs.remove(&format!("rh{i}"));
                    }
                    ch = true;
                }
            }
            if let Some(v) = num_row(ui, bufs, &format!("rh{i}"), "Height (px)", *h) {
                if v > 0 {
                    *h = v.min(16384);
                    if *keep_aspect {
                        *w = ((*h as f64 * iw as f64 / ih.max(1) as f64).round() as usize).clamp(1, 16384);
                        bufs.remove(&format!("rw{i}"));
                    }
                    ch = true;
                }
            }
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (label, f) in [("× 2", 2.0f64), ("÷ 2", 0.5), ("× 0.75", 0.75), ("× 1.5", 1.5)] {
                    if th::button(ui, label, Kind::Dark, true).clicked() {
                        *w = ((iw as f64 * f).round() as usize).clamp(1, 16384);
                        *h = ((ih as f64 * f).round() as usize).clamp(1, 16384);
                        bufs.remove(&format!("rw{i}"));
                        bufs.remove(&format!("rh{i}"));
                        ch = true;
                    }
                }
            });
            ui.add_space(6.0);
            if hd && ch {
                *w = (*w + 1) & !1;
                *h = (*h + 1) & !1;
                bufs.remove(&format!("rw{i}"));
                bufs.remove(&format!("rh{i}"));
            }
            let names: Vec<String> = Resample::ALL.iter().map(|m| m.name().to_string()).collect();
            let tip = if hd {
                "An @2x keeps an even size, so its 1x is exactly half. Smaller always averages the pixels each new one covers, so nothing rings. Larger: Smooth blends, Crisp is sharper but never overshoots, Pixels keeps hard pixels."
            } else {
                "Smaller always averages the pixels each new one covers, so nothing rings. Larger: Smooth blends, Crisp is sharper but never overshoots, Pixels keeps hard pixels."
            };
            if let Some(k) = th::tipped(ui, tip, |ui| th::dropdown_row(ui, &format!("rm{i}"), "How to resample", mode.name(), &names)) {
                *mode = Resample::ALL[k];
                ch = true;
            }
        }
        Op::Flip { horizontal } => {
            let mut h = *horizontal;
            if th::switch_row(ui, &format!("fl{i}"), "Left to right (off: down)", &mut h) {
                *horizontal = h;
                ch = true;
            }
        }
        Op::Rotate { quarter_turns } => {
            let names = ["90° to the right".to_string(), "180°".to_string(), "90° to the left".to_string()];
            let cur = names[(*quarter_turns as usize + 3) % 4 % 3].clone();
            if let Some(k) = th::dropdown_row(ui, &format!("ro{i}"), "Turn", &cur, &names) {
                *quarter_turns = [1, 2, 3][k];
                ch = true;
            }
        }
        Op::Crop { x, y, w, h } => {
            for (id, label, val, hi) in [("cx", "Left (px)", x as &mut usize, iw), ("cy", "Top (px)", y, ih), ("cw", "Width (px)", w, iw), ("chh", "Height (px)", h, ih)] {
                if let Some(v) = num_row(ui, bufs, &format!("{id}{i}"), label, *val) {
                    *val = v.min(hi);
                    ch = true;
                }
            }
        }
        Op::Trim { threshold, keep_center } => {
            ch |= th::slider(ui, &format!("tr{i}"), "Empty up to an alpha of", threshold, 0.0, 0.5, Some(0.0), |v| format!("{:.0}%", v * 100.0));
            ch |= th::tipped(ui, "osu! draws most elements by their middle. Kept centered, the same is taken from opposite sides, so it stays where it was in game.", |ui| th::switch_row(ui, &format!("trc{i}"), "Keep it centered", keep_center));
        }
        Op::Adjust { brightness, contrast, saturation, hue } => {
            ch |= th::slider(ui, &format!("ab{i}"), "Brightness", brightness, -1.0, 1.0, Some(0.0), |v| format!("{:+.0}", v * 100.0));
            ch |= th::slider(ui, &format!("ac{i}"), "Contrast", contrast, -1.0, 1.0, Some(0.0), |v| format!("{:+.0}", v * 100.0));
            ch |= th::slider(ui, &format!("as{i}"), "Saturation", saturation, -1.0, 1.0, Some(0.0), |v| format!("{:+.0}", v * 100.0));
            ch |= th::slider(ui, &format!("ah{i}"), "Hue", hue, -180.0, 180.0, Some(0.0), |v| format!("{v:+.0}°"));
        }
        Op::Tint { rgb, strength } => {
            let u = [(rgb[0] * 255.0).round().clamp(0.0, 255.0) as u8, (rgb[1] * 255.0).round().clamp(0.0, 255.0) as u8, (rgb[2] * 255.0).round().clamp(0.0, 255.0) as u8];
            let cur_hex = format!("#{:02x}{:02x}{:02x}", u[0], u[1], u[2]);
            let key = format!("tc{i}");
            let buf = bufs.entry(key.clone()).or_insert_with(|| cur_hex.clone());
            let (resp, row_rect) = th::text_row_pad(ui, &key, "Color (#rrggbb)", buf, 34.0);
            let text = buf.clone();
            if resp.changed() {
                if let Some(c) = crate::state::hex_to_rgb(&text) {
                    *rgb = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
                    ch = true;
                }
            } else if !resp.has_focus() && text != cur_hex {
                bufs.insert(key.clone(), cur_hex);
            }
            let sw = Rect::from_center_size(Pos2::new(row_rect.right() - 22.0, row_rect.center().y), Vec2::new(24.0, 24.0));
            if let Some(c) = crate::ui::swatch_picker(ui, &format!("skt{i}"), sw, u) {
                *rgb = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
                bufs.insert(key, format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
                ch = true;
            }
            ch |= th::slider(ui, &format!("ts{i}"), "Strength", strength, 0.0, 1.0, Some(0.5), |v| format!("{:.0}%", v * 100.0));
        }
        Op::Opacity { factor } => {
            ch |= th::slider(ui, &format!("op{i}"), "Opacity", factor, 0.0, 1.0, Some(1.0), |v| format!("{:.0}%", v * 100.0));
        }
        Op::Invert => {}
        Op::Blur { sigma } => {
            ch |= th::slider(ui, &format!("bl{i}"), "Blur radius", sigma, 0.1, 20.0, Some(1.5), |v| format!("{v:.1} px"));
        }
        Op::Sharpen { amount, sigma } => {
            ch |= th::tipped(ui, "Held between the pixels around each one, so it leaves no halos.", |ui| {
                let a = th::slider(ui, &format!("sa{i}"), "Amount", amount, 0.0, 3.0, Some(0.8), |v| format!("{:.0}%", v * 100.0));
                let b = th::slider(ui, &format!("ss{i}"), "Radius", sigma, 0.3, 6.0, Some(1.2), |v| format!("{v:.1} px"));
                a | b
            });
        }
        Op::Dehalo(o) => {
            ch |= th::tipped(ui, "After vs-jetpack's dehalo_alpha and fine_dehalo.", |ui| th::switch_row(ui, &format!("hf{i}"), "Fine dehalo (spares lines)", &mut o.fine));
            ch |= th::slider(ui, &format!("hb{i}"), "Blur", &mut o.blur, 0.5, 4.0, None, |v| format!("{v:.2}"));
            ch |= th::slider(ui, &format!("hl{i}"), "Low sensitivity", &mut o.lowsens, -1.0, 100.0, None, |v| if v < 0.0 { "no mask".into() } else { format!("{v:.0}") });
            ch |= th::slider(ui, &format!("hh{i}"), "High sensitivity", &mut o.highsens, -1.0, 100.0, None, |v| if v < 0.0 { "no mask".into() } else { format!("{v:.0}") });
            ch |= th::slider(ui, &format!("hs{i}"), "Supersampling", &mut o.ss, 1.0, 3.0, None, |v| format!("{v:.2}x"));
            ch |= th::tipped(ui, "Bright halos are taken away by the bright strength, dark ones by the dark strength.", |ui| {
                let a = th::slider(ui, &format!("hbr{i}"), "Bright halo strength", &mut o.brightstr, 0.0, 1.0, None, |v| format!("{:.0}%", v * 100.0));
                let b = th::slider(ui, &format!("hd{i}"), "Dark halo strength", &mut o.darkstr, 0.0, 1.0, None, |v| format!("{:.0}%", v * 100.0));
                a | b
            });
            ch |= slider_u8(ui, &format!("hi{i}"), "Iterations", &mut o.iterations, 1, 5);
            if o.fine {
                ch |= slider_u8(ui, &format!("hx{i}"), "Halo width (px)", &mut o.rx, 1, 8);
                o.ry = o.rx;
                ch |= th::slider(ui, &format!("hm{i}"), "Line edges from", &mut o.thmi, 0.0, 255.0, None, |v| format!("{v:.0}"));
                ch |= th::slider(ui, &format!("hM{i}"), "Line edges up to", &mut o.thma, 1.0, 255.0, None, |v| format!("{v:.0}"));
                ch |= th::slider(ui, &format!("hn{i}"), "Details from", &mut o.thlimi, 0.0, 255.0, None, |v| format!("{v:.0}"));
                ch |= th::slider(ui, &format!("hN{i}"), "Details up to", &mut o.thlima, 1.0, 255.0, None, |v| format!("{v:.0}"));
                ch |= th::switch_row(ui, &format!("hx2{i}"), "Spare close edges", &mut o.exclude);
                ch |= th::slider(ui, &format!("hp{i}"), "Edge processing", &mut o.edgeproc, 0.0, 3.0, None, |v| format!("{v:.2}"));
            }
            ch |= target_row(ui, &format!("ht{i}"), &mut o.target);
            ch |= mask_controls(ui, &format!("hk{i}"), &mut o.mask, true);
        }
        Op::Denoise(o) => {
            let names: Vec<String> = DenoiseKind::ALL.iter().map(|k| k.name().to_string()).collect();
            if let Some(k) = th::dropdown_row(ui, &format!("nk{i}"), "Method", o.kind.name(), &names) {
                o.kind = DenoiseKind::ALL[k];
                ch = true;
            }
            if o.kind == DenoiseKind::NlMeans {
                ch |= th::slider(ui, &format!("nh{i}"), "Strength (noise to remove)", &mut o.h, 0.5, 30.0, None, |v| format!("{v:.1} levels"));
                ch |= slider_u8(ui, &format!("na{i}"), "Search radius", &mut o.search, 1, 6);
                ch |= slider_u8(ui, &format!("ns{i}"), "Similarity radius", &mut o.patch, 0, 5);
            } else {
                ch |= th::slider(ui, &format!("nss{i}"), "Distance", &mut o.sigma_s, 0.5, 6.0, None, |v| format!("{v:.1} px"));
                ch |= th::slider(ui, &format!("nsr{i}"), "Difference", &mut o.sigma_r, 1.0, 60.0, None, |v| format!("{v:.0} levels"));
            }
            ch |= target_row(ui, &format!("nt{i}"), &mut o.target);
            ch |= th::tipped(ui, "The mask is turned around by default: noise is taken out away from the edges, so details stay sharp.", |ui| mask_controls(ui, &format!("nm{i}"), &mut o.mask, true));
        }
        Op::AntiAlias(o) => {
            ch |= th::tipped(ui, "Edges are smoothed along their own direction, within the mask, at a larger size. (Not the neural scalers of vs-jetpack.)", |ui| th::slider(ui, &format!("ar{i}"), "Working size", &mut o.rfactor, 1.0, 4.0, None, |v| format!("{v:.1}x")));
            ch |= th::slider(ui, &format!("ae{i}"), "Reach along an edge", &mut o.reach, 1.0, 12.0, None, |v| format!("{v:.1} px"));
            ch |= slider_u8(ui, &format!("ap{i}"), "Passes", &mut o.passes, 1, 6);
            ch |= th::switch_row(ui, &format!("af{i}"), "Clean up afterwards", &mut o.postfilter);
            ch |= target_row(ui, &format!("at{i}"), &mut o.target);
            ch |= mask_controls(ui, &format!("am{i}"), &mut o.mask, true);
        }
        Op::Expand { amount, fill } => {
            if let Some(v) = num_row(ui, bufs, &format!("ex{i}"), "On every side (px)", *amount) {
                *amount = v.min(4096);
                ch = true;
            }
            let names: Vec<String> = Fill::ALL.iter().map(|f| f.name().to_string()).collect();
            if let Some(k) = th::dropdown_row(ui, &format!("ef{i}"), "Fill with", fill.name(), &names) {
                *fill = Fill::ALL[k];
                ch = true;
            }
        }
        Op::Deband { radius, threshold, iterations, grain, grain_size, kind, mono, room, luma, limit, elast, protect, adv, target } => {
            use edit::DebandMode as M;
            let modes: Vec<String> = M::ALL.iter().map(|m| m.name().to_string()).collect();
            let tip = match adv.mode {
                M::Relax => "Rebuilds the smooth gradient the bands were rounded from, then relaxes it as far as the stored levels allow. Steps larger than the largest band step stay sharp, unless the slope around them explains them. Works on the picture as it would be saved (rounded to whole levels first), so it fits best before blur or resize.",
                M::Curve => "Rebuilds each band as a smooth curve between its neighbors. Steps larger than the largest band step stay sharp, unless the slope around them explains them. Works on the picture as it would be saved (rounded to whole levels first), so it fits best before blur or resize.",
                M::Rebuild => "Rebuilds each band as a straight slope between its neighbors (leaves faint creases where the slope bends).",
                M::Smooth => "Averages nearby pixels that differ by less than the threshold. For pictures that were already blurred or resized.",
            };
            if let Some(k) = th::tipped(ui, tip, |ui| th::dropdown_row(ui, &format!("dmode{i}"), "Method", adv.mode.name(), &modes)) {
                adv.mode = M::ALL[k];
                if adv.mode == M::Smooth && adv.thr1 == 0.0 {
                    // vszip's two extra limits: wide for the references (slopes are no reason to stop), the line limit as the threshold
                    adv.thr1 = 40.0;
                    adv.thr2 = *threshold;
                }
                ch = true;
            }
            ch |= target_row(ui, &format!("dtg{i}"), target);
            let rebuild = adv.mode.rebuilds();
            if rebuild {
                ch |= th::slider(ui, &format!("dr{i}"), "Bands up to", radius, 2.0, 128.0, None, |v| format!("{:.0} px wide", v * 2.0));
            } else {
                ch |= th::slider(ui, &format!("dr{i}"), "Radius", radius, 2.0, 128.0, None, |v| format!("{v:.0} px"));
            }
            ch |= th::slider(ui, &format!("dt{i}"), if rebuild { "Largest band step" } else { "Threshold" }, threshold, 1.0, 40.0, None, |v| format!("{v:.1} levels"));
            if matches!(adv.mode, M::Relax | M::Smooth) {
                let mut it = *iterations as f32;
                let label = if adv.mode == M::Relax { "Relaxing" } else { "Iterations" };
                if th::slider(ui, &format!("di{i}"), label, &mut it, 1.0, 12.0, None, |v| if adv.mode == M::Relax { format!("{:.0} passes", v * 8.0) } else { format!("{v:.0}") }) {
                    *iterations = it.round().max(1.0) as usize;
                    ch = true;
                }
            }
            if adv.mode == M::Smooth {
                ch |= th::slider(ui, &format!("dt1{i}"), "Reference limit (thr1)", &mut adv.thr1, 0.0, 40.0, None, |v| if v < 0.05 { "as threshold".to_string() } else { format!("{v:.1} levels") });
                ch |= th::slider(ui, &format!("dt2{i}"), "Line limit (thr2)", &mut adv.thr2, 0.0, 40.0, None, |v| if v < 0.05 { "as threshold".to_string() } else { format!("{v:.1} levels") });
            }
            ch |= th::slider(ui, &format!("dq{i}"), "Limit the change to", limit, 0.0, 16.0, None, |v| if v < 0.05 { "no limit".to_string() } else { format!("{v:.1} levels") });
            if *limit > 0.0 {
                ch |= th::slider(ui, &format!("de{i}"), "Limit elasticity", elast, 1.1, 8.0, None, |v| format!("{v:.1}"));
            }
            let names: Vec<String> = Grain::ALL.iter().map(|g| g.name().to_string()).collect();
            if let Some(k) = th::dropdown_row(ui, &format!("dk{i}"), "Grain", kind.name(), &names) {
                *kind = Grain::ALL[k];
                ch = true;
            }
            if *kind != Grain::None {
                let label = if *kind == Grain::Poisson { "Grain at mid-gray" } else { "Grain strength" };
                ch |= th::slider(ui, &format!("dg{i}"), label, grain, 0.0, 3.0, None, |v| format!("{v:.2} levels"));
                ch |= th::slider(ui, &format!("dgs{i}"), "Grain size", grain_size, 1.0, 6.0, None, |v| if v <= 1.0 { "1 px (fine)".to_string() } else { format!("{v:.1} px") });
                ch |= th::switch_row(ui, &format!("dm{i}"), "Gray grain", mono);
                ch |= luma_controls(ui, &format!("dl{i}"), "Grain in the dark (luma scaling)", luma);
            }
            ch |= mask_controls(ui, &format!("dmk{i}"), protect, false);
            ch |= th::switch_row(ui, &format!("dx{i}"), "Make room for cut-off glows", room);
        }
    }
    ch
}

fn slider_u8(ui: &mut Ui, id: &str, label: &str, v: &mut u8, lo: u8, hi: u8) -> bool {
    let mut f = *v as f32;
    if th::slider(ui, id, label, &mut f, lo as f32, hi as f32, None, |x| format!("{x:.0}")) {
        *v = f.round() as u8;
        return true;
    }
    false
}

fn target_row(ui: &mut Ui, id: &str, t: &mut Target) -> bool {
    let names: Vec<String> = Target::ALL.iter().map(|k| k.name().to_string()).collect();
    if let Some(k) = th::dropdown_row(ui, id, "Works on", t.name(), &names) {
        *t = Target::ALL[k];
        return true;
    }
    false
}

/// The controls of an edge mask that limits a filter.
fn mask_controls(ui: &mut Ui, id: &str, m: &mut Mask, with_luma: bool) -> bool {
    let mut ch = th::switch_row(ui, &format!("{id}e"), "Limit with an edge mask", &mut m.enabled);
    if m.enabled {
        ch |= th::slider(ui, &format!("{id}t"), "Mask threshold", &mut m.threshold, 1.0, 255.0, None, |v| format!("{v:.0}"));
        ch |= slider_u8(ui, &format!("{id}g"), "Mask grow (px)", &mut m.grow, 0, 12);
        ch |= slider_u8(ui, &format!("{id}s"), "Mask softening", &mut m.soften, 0, 6);
        ch |= th::switch_row(ui, &format!("{id}i"), "Away from the edges instead", &mut m.invert);
    }
    if with_luma {
        ch |= luma_controls(ui, &format!("{id}l"), "Favor dark areas (luma scaling)", &mut m.luma);
    }
    if m.enabled || (with_luma && m.luma.scaling != 0.0) {
        ch |= th::switch_row(ui, &format!("{id}v"), "Show the mask", &mut m.show);
    } else if m.show {
        m.show = false;
        ch = true;
    }
    ch
}

/// Luma scaling (vsmasktools' `adg_mask`, as vsdeband's `Grainer` uses it): more of the filter in the dark, hardly any in the light.
fn luma_controls(ui: &mut Ui, id: &str, label: &str, l: &mut LumaScale) -> bool {
    th::slider(ui, &format!("{id}s"), label, &mut l.scaling, -20.0, 20.0, Some(0.0), |v| if v == 0.0 { "off".to_string() } else if v > 0.0 { format!("dark {v:.1}") } else { format!("bright {:.1}", -v) })
}
