//! Changes to the keys: selecting, undo, adding, deleting and moving keys, the whole-property operations, and baking a shift.
use super::*;

pub(super) fn select_prop(st: &mut Studio, i: usize) {
    if st.motion.prop != i {
        st.motion.prop = i;
        if st.motion.curves {
            st.motion.sel.clear();
        }
        st.motion.vrange = None;
    }
}

pub(super) fn commit(st: &mut Studio) {
    st.bufs.clear();
    st.edited();
}

/// What undo keeps: the full settings JSON so New, Apply effect, Load history, Import, and motion edits all undo cleanly.
pub(super) fn snapshot(settings: &Settings) -> Settings {
    settings.clone()
}

fn restore(settings: &mut Settings, snap: Settings) {
    *settings = snap;
}

pub fn undo(st: &mut Studio) {
    if let Some(prev) = st.motion.undo.pop() {
        st.motion.last_snap = None;
        st.motion.redo.push(snapshot(&st.settings));
        restore(&mut st.settings, prev);
        st.motion.sel.clear();
        commit(st);
    }
}

pub fn redo(st: &mut Studio) {
    if let Some(next) = st.motion.redo.pop() {
        st.motion.last_snap = None;
        st.motion.undo.push(snapshot(&st.settings));
        restore(&mut st.settings, next);
        st.motion.sel.clear();
        commit(st);
    }
}

pub(super) fn add_key_at_playhead(st: &mut Studio, total: f32) {
    let tau = playhead(st).unwrap_or(st.motion.last_tau).clamp(0.0, total);
    let pid = LANES[st.motion.prop].0;
    let v = if st.motion.prop == COLOR_LANE {
        let parsed = &st.settings;
        let c = keys::eval_color(&parsed.color_keys, tau, parsed.design_length());
        pack_rgb([c[0].round().clamp(0.0, 255.0) as u8, c[1].round().clamp(0.0, 255.0) as u8, c[2].round().clamp(0.0, 255.0) as u8])
    } else {
        val_at(st, pid, tau) as f64
    };
    st.motion.remember(&st.settings);
    let mut keys = read(&st.settings, pid);
    let t = (tau as f64).round();
    if keys.iter().any(|k| k.t == Some(t)) {
        return;
    }
    let new = EKey { t: Some(t), v, e: "linear".into() };
    keys.push(new.clone());
    sort(&mut keys);
    let idx = keys.iter().position(|k| *k == new).unwrap_or(0);
    write(&mut st.settings, pid, &keys);
    st.motion.sel = vec![(st.motion.prop, idx)];
    commit(st);
}

pub(super) fn delete_selected(st: &mut Studio) {
    if st.motion.sel.is_empty() {
        return;
    }
    st.motion.remember(&st.settings);
    for p in 0..LANES.len() {
        let sel = st.motion.selected_in(p);
        if sel.is_empty() {
            continue;
        }
        let mut keys = read(&st.settings, LANES[p].0);
        let keep: Vec<EKey> = keys.iter().enumerate().filter(|(i, _)| !sel.contains(i)).map(|(_, k)| k.clone()).collect();
        // a property always keeps at least one key
        keys = if keep.is_empty() { vec![keys[0].clone()] } else { keep };
        write(&mut st.settings, LANES[p].0, &keys);
    }
    st.motion.sel.clear();
    commit(st);
}

/// Move the selected keys by `dt` ms and `dv` in value, within the room their neighbours leave.
pub(super) fn nudge(st: &mut Studio, dt: f32, dv: f64, total: f32) {
    if st.motion.sel.is_empty() {
        return;
    }
    st.motion.remember(&st.settings);
    apply_move(st, None, dt, dv, total);
    commit(st);
}

/// Apply a move to the selection relative to `orig` (the keys when a drag began) or to the current keys.
pub(super) fn apply_move(st: &mut Studio, orig: Option<&Vec<(usize, Vec<EKey>)>>, mut dt: f32, dv: f64, total: f32) {
    let props: Vec<usize> = (0..LANES.len()).filter(|p| !st.motion.selected_in(*p).is_empty()).collect();
    let base: Vec<(usize, Vec<EKey>)> = match orig {
        Some(o) => o.clone(),
        None => props.iter().map(|p| (*p, read(&st.settings, LANES[*p].0))).collect(),
    };
    // the room: no key may pass an unselected neighbour (or the two ends of the animation)
    let (mut lo, mut hi) = (f32::MIN, f32::MAX);
    for (p, keys) in &base {
        let sel = st.motion.selected_in(*p);
        for &i in &sel {
            let k = &keys[i];
            if k.t.is_none() || (i == 0 && k.t.unwrap_or(0.0) <= 0.0) {
                continue; // the end key and a first key at zero stay where they are
            }
            let t = k.at(total);
            lo = lo.max(0.0 - t);
            hi = hi.min(total - t);
            if i > 0 && !sel.contains(&(i - 1)) {
                lo = lo.max(keys[i - 1].at(total) + 1.0 - t);
            }
            if i + 1 < keys.len() && !sel.contains(&(i + 1)) {
                hi = hi.min(keys[i + 1].at(total) - 1.0 - t);
            }
        }
    }
    dt = dt.clamp(lo.min(0.0), hi.max(0.0));
    for (p, keys) in &base {
        let sel = st.motion.selected_in(*p);
        let mut out = keys.clone();
        for &i in &sel {
            let k = &mut out[i];
            if let Some(t) = k.t {
                if !(i == 0 && t <= 0.0) {
                    k.t = Some((t + dt as f64).round());
                }
            }
            if *p != COLOR_LANE {
                k.v += dv;
            }
        }
        write(&mut st.settings, LANES[*p].0, &out);
    }
}

/// Whole-property operations for the settings page.
pub fn reverse(st: &mut Studio) {
    let pid = LANES[st.motion.prop].0;
    let total = st.settings.design_length();
    st.motion.remember(&st.settings);
    let keys = read(&st.settings, pid);
    let mut out: Vec<EKey> = Vec::new();
    for (i, k) in keys.iter().enumerate().rev() {
        // the easing of a step is stored on the key it starts from, so it moves to the key now in front of it
        let e = if i > 0 { reverse_ease(&keys[i - 1].e) } else { "linear".to_string() };
        out.push(EKey { t: Some(if k.t.is_none() { 0.0 } else { (total as f64 - k.t.unwrap_or(0.0)).max(0.0) }), v: k.v, e });
    }
    if let Some(l) = out.last_mut() {
        l.e = "linear".into();
    }
    sort(&mut out);
    write(&mut st.settings, pid, &out);
    st.motion.sel.clear();
    commit(st);
}

/// An easing played backwards in time is its mirror; the names only cover the ones that have a counterpart.
fn reverse_ease(e: &str) -> String {
    match e {
        "ease-in" => "ease-out",
        "ease-out" => "ease-in",
        "ease-in cubic" => "ease-out cubic",
        "ease-out cubic" => "ease-in cubic",
        other => other,
    }
    .to_string()
}

pub fn flip(st: &mut Studio) {
    if st.motion.prop == COLOR_LANE {
        return;
    }
    let pid = LANES[st.motion.prop].0;
    st.motion.remember(&st.settings);
    let mut keys = read(&st.settings, pid);
    let lo = keys.iter().map(|k| k.v).fold(f64::MAX, f64::min);
    let hi = keys.iter().map(|k| k.v).fold(f64::MIN, f64::max);
    for k in &mut keys {
        k.v = lo + hi - k.v;
    }
    write(&mut st.settings, pid, &keys);
    commit(st);
}

/// Give every step of the selected property the same easing.
pub fn ease_all(st: &mut Studio, name: &str) {
    let pid = LANES[st.motion.prop].0;
    st.motion.remember(&st.settings);
    let mut keys = read(&st.settings, pid);
    for k in &mut keys {
        k.e = name.to_string();
    }
    write(&mut st.settings, pid, &keys);
    commit(st);
}

/// Back to what a fresh animation has for this property.
pub fn reset(st: &mut Studio) {
    if st.motion.prop == COLOR_LANE {
        // a plain tint: white all the way
        st.motion.remember(&st.settings);
        let white = |t| keys::Key { t, v: [255.0; 3], ease: "linear".into() };
        st.settings.color_keys = vec![white(keys::KeyTime::Ms(0.0)), white(keys::KeyTime::End)];
        st.motion.sel.clear();
        commit(st);
        return;
    }
    let pid = LANES[st.motion.prop].0;
    st.motion.remember(&st.settings);
    let i = engine::settings::PROPS.iter().position(|p| *p == pid).expect("known property");
    st.settings.props[i] = Settings::from_json(&engine::presets::base_settings()).props[i].clone();
    st.motion.sel.clear();
    commit(st);
}

/// One point of a rebuilt curve: where it goes (`t`), where on the old curve its value is read (`tau`), and the original key whose
/// easing it keeps (`None` = a sampled point, joined to the next one in a straight line).
pub(super) struct Pt {
    t: f32,
    tau: f32,
    ease_of: Option<usize>,
    /// A point that has to stay: the ends, the original keys and where the window cuts. The others only follow a curve and are thinned.
    keep: bool,
}

/// The points that make the animation shown with a time `shift` (ms) the animation of a curve with no shift.
///
/// The frames show the old curve at `clamp(t + shift, 0, total)` for t from 0 to `total`. A step of the old curve that lies fully inside
/// that window is kept as it is (moved by `-shift`, with its easing). A step the window cuts through is read off every 5 ms and joined
/// in straight lines, which follows any easing to well under a thousandth. Before the window (shift < 0) and after it (shift > 0) the
/// curve holds its first or last value.
fn rebase(key_times: &[f32], shift: f32, total: f32) -> Vec<Pt> {
    let a = shift.clamp(0.0, total);
    let b = (total + shift).clamp(0.0, total);
    let find = |tau: f32| key_times.iter().position(|t| (t - tau).abs() < 1e-3);
    let mut bps: Vec<(f32, Option<usize>)> = vec![(a, find(a))];
    for (i, t) in key_times.iter().enumerate() {
        if *t > a + 1e-3 && *t < b - 1e-3 {
            bps.push((*t, Some(i)));
        }
    }
    bps.push((b, find(b)));
    let mut out: Vec<Pt> = vec![];
    if shift < 0.0 {
        out.push(Pt { t: 0.0, tau: 0.0, ease_of: None, keep: true });
    }
    for w in bps.windows(2) {
        let (p, q) = (w[0], w[1]);
        let exact = matches!((p.1, q.1), (Some(i), Some(j)) if j == i + 1);
        out.push(Pt { t: p.0 - shift, tau: p.0, ease_of: if exact { p.1 } else { None }, keep: true });
        if !exact {
            let mut tau = p.0 + 5.0;
            while tau < q.0 - 2.5 {
                out.push(Pt { t: tau - shift, tau, ease_of: None, keep: false });
                tau += 5.0;
            }
        }
    }
    let last = bps[bps.len() - 1];
    out.push(Pt { t: last.0 - shift, tau: last.0, ease_of: None, keep: true });
    if shift > 0.0 {
        out.push(Pt { t: total, tau: total, ease_of: None, keep: true });
    }
    out.dedup_by(|y, x| (y.t - x.t).abs() < 1e-3);
    out
}

/// Drop the points that only follow a curve and are not needed to follow it: between two points that stay, the point that is furthest from
/// the straight line joining them stays if it is further than `tolerance` (of the range of the values), and so on in each half. A cut
/// through a linear step leaves nothing between its ends; a cut through an eased step keeps a handful of points.
pub(super) fn thin(pts: Vec<Pt>, value: &dyn Fn(f32) -> Vec<f32>, tolerance: f32) -> Vec<Pt> {
    let vals: Vec<Vec<f32>> = pts.iter().map(|p| value(p.tau)).collect();
    let comps = vals.first().map(|v| v.len()).unwrap_or(0);
    let scale: Vec<f32> = (0..comps)
        .map(|c| {
            let (lo, hi) = vals.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v[c]), a.1.max(v[c])));
            ((hi - lo).abs()).max(1e-3)
        })
        .collect();
    let mut keep: Vec<bool> = pts.iter().map(|p| p.keep).collect();
    let n = pts.len();
    // the runs of points that may go, between two that stay
    let mut stack: Vec<(usize, usize)> = vec![];
    let mut last = 0usize;
    for i in 1..n {
        if keep[i] {
            if i > last + 1 {
                stack.push((last, i));
            }
            last = i;
        }
    }
    while let Some((a, b)) = stack.pop() {
        let (ta, tb) = (pts[a].t, pts[b].t);
        let (mut worst, mut at) = (0.0f32, None);
        for i in a + 1..b {
            let u = if tb > ta { (pts[i].t - ta) / (tb - ta) } else { 0.0 };
            let dev = (0..comps).map(|c| ((vals[a][c] + (vals[b][c] - vals[a][c]) * u) - vals[i][c]).abs() / scale[c]).fold(0.0, f32::max);
            if dev > worst {
                worst = dev;
                at = Some(i);
            }
        }
        if let Some(i) = at.filter(|_| worst > tolerance) {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    pts.into_iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| p).collect()
}

/// Make the time shift the base: rebuild every curve so that, with a shift of 0, the animation is the one that is shown now.
/// The first point is at 0 and the last at the animation's length, so the animation keeps its length.
pub fn bake_shift(st: &mut Studio) -> bool {
    let s = st.settings.clone();
    let shift = s.shift;
    if s.is_seamless() || shift.abs() < 0.5 {
        return false;
    }
    let total = s.design_length();
    st.motion.remember(&st.settings);
    let time_of = |t: Option<f64>| t.map(|t| t as f32).unwrap_or(total);
    for (pid, _) in PROPS.iter() {
        let old = read(&st.settings, pid);
        let times: Vec<f32> = old.iter().map(|k| time_of(k.t)).collect();
        let nk = s.prop(pid);
        let pts = thin(rebase(&times, shift, total), &|tau| vec![keys::eval(nk, tau, total)], 0.006);
        let n = pts.len();
        let new: Vec<EKey> = pts
            .iter()
            .enumerate()
            .map(|(i, p)| EKey {
                // every curve ends at the animation's length as a number: that is what keeps the length itself
                t: Some(if i + 1 == n { total as f64 } else { (p.t as f64 * 1000.0).round() / 1000.0 }),
                v: keys::eval(nk, p.tau, total) as f64,
                e: p.ease_of.map(|j| old[j].e.clone()).unwrap_or_else(|| "linear".into()),
            })
            .collect();
        write(&mut st.settings, pid, &new);
    }
    // the colour keys run on the same clock
    if !s.color_keys.is_empty() {
        let old = &s.color_keys;
        let times: Vec<f32> = old.iter().map(|k| k.t.at(total)).collect();
        let pts = thin(rebase(&times, shift, total), &|tau| keys::eval_color(old, tau, total).to_vec(), 0.004);
        let n = pts.len();
        st.settings.color_keys = pts
            .iter()
            .enumerate()
            .map(|(i, p)| keys::Key {
                t: keys::KeyTime::Ms(if i + 1 == n { total } else { (p.t * 1000.0).round() / 1000.0 }),
                v: keys::eval_color(old, p.tau, total).map(|c| c.round().clamp(0.0, 255.0)),
                ease: p.ease_of.map(|j| old[j].ease.clone()).unwrap_or_else(|| "linear".into()),
            })
            .collect();
    }
    st.settings.shift = 0.0;
    st.motion.sel.clear();
    st.status = format!("The {} ms shift is part of the keys now; the shift is 0", nice(shift));
    commit(st);
    true
}
