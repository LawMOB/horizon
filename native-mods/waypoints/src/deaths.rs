// Automatic death markers are scoped to the save/server, across dimensions.
use super::{SavedData, State, Waypoint, MAX_POINTS, default_size};
use mod_api::{ClientHost, ConfigFileError, ConfigPath};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const KEEP: usize = 5;
const RED: u32 = 0xffff5555;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Spot { dimension: String, pos: [i32; 3] }

#[derive(Clone, Debug)]
struct DeathJob {
    token: u64,
    initial: Spot,
    latest: Spot,
    order: Option<u64>,
    written: Option<Spot>,
}

#[derive(Default)]
pub(super) struct DeathTracker {
    initialized: bool,
    dead: bool,
    known: Option<Spot>,
    awaiting: Option<u64>,
    serial: u64,
    jobs: VecDeque<DeathJob>,
    cleanup: bool,
}

impl DeathTracker {
    fn enqueue(&mut self, spot: Spot, provisional: bool) {
        self.serial = self.serial.wrapping_add(1);
        let token = self.serial;
        self.jobs.push_back(DeathJob { token, initial: spot.clone(), latest: spot, order: None, written: None });
        self.awaiting = provisional.then_some(token);
    }

    fn observe(&mut self, dead: Option<bool>, known: Option<Spot>, here: Option<Spot>) {
        if !self.initialized {
            self.initialized = true;
            self.dead = dead.unwrap_or(false);
            self.known = known;
            return; // A death from before login is only a baseline.
        }
        let fell = dead == Some(true) && !self.dead;
        if let Some(dead) = dead { self.dead = dead; }
        let changed = known != self.known;
        self.known = known.clone();
        if fell {
            self.awaiting = None;
            if changed && let Some(spot) = known {
                self.enqueue(spot, false);
            } else if let Some(spot) = here {
                self.enqueue(spot, true);
            }
            return;
        }
        if changed && let Some(spot) = known {
            if let Some(token) = self.awaiting.take() {
                if let Some(job) = self.jobs.iter_mut().find(|job| job.token == token) { job.latest = spot; }
            } else {
                // Immediate respawn may never expose a zero-health client tick.
                self.enqueue(spot, false);
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Mark { order: u64, dimension: String }
fn first_number() -> u64 { 1 }
#[derive(Serialize, Deserialize)]
struct Index {
    #[serde(default = "first_number")]
    next: u64,
    #[serde(default)]
    marks: Vec<Mark>,
}
impl Default for Index {
    fn default() -> Self { Self { next: 1, marks: Vec::new() } }
}

fn path(host: &dyn ClientHost, state: &State, dimension: Option<&str>) -> Result<ConfigPath, String> {
    let scope = state.scope.as_deref().ok_or_else(|| super::gui::tr(host, "error_world"))?;
    let hash = scope.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    let name = dimension.map(|dim| dim.replace(':', "_")).unwrap_or_else(|| "deaths".into());
    ConfigPath::new(&format!("worlds/{hash:016x}/{name}.json")).map_err(|error| error.to_string())
}

fn index(host: &dyn ClientHost, state: &State) -> Result<Index, String> {
    match host.data_files().read(&path(host, state, None)?) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(ConfigFileError::NotFound) => Ok(Index::default()),
        Err(error) => Err(error.to_string()),
    }
}
fn save_index(host: &dyn ClientHost, state: &State, index: &Index) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(index).map_err(|error| error.to_string())?;
    host.data_files().write(&path(host, state, None)?, &bytes).map_err(|error| error.to_string())
}
fn dimension(host: &dyn ClientHost, state: &State, dimension: &str) -> Result<SavedData, String> {
    if state.view_dimension == dimension && state.path.is_some() {
        return Ok(SavedData { waypoints: state.waypoints.clone(), deleted: state.deleted.clone() });
    }
    match host.data_files().read(&path(host, state, Some(dimension))?) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(ConfigFileError::NotFound) => Ok(SavedData::default()),
        Err(error) => Err(error.to_string()),
    }
}
fn save_dimension(host: &dyn ClientHost, state: &mut State, dimension: &str, saved: SavedData) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&saved).map_err(|error| error.to_string())?;
    host.data_files().write(&path(host, state, Some(dimension))?, &bytes).map_err(|error| error.to_string())?;
    if state.view_dimension == dimension {
        state.waypoints = saved.waypoints;
        state.deleted = saved.deleted;
        state.next_id = state.waypoints.iter().chain(&state.deleted).map(|p| p.id).max().unwrap_or(0).saturating_add(1);
        if state.editor.is_none() { state.screen = None; }
    }
    Ok(())
}
fn next_id(host: &dyn ClientHost, saved: &SavedData) -> Result<u64, String> {
    saved.waypoints.iter().chain(&saved.deleted).map(|p| p.id).max().unwrap_or(0)
        .checked_add(1).filter(|id| *id < u64::MAX).ok_or_else(|| super::gui::tr(host, "error_ids"))
}
fn matches(point: &Waypoint, order: u64) -> bool { point.death && point.death_order == order }

pub(super) fn move_point(host: &dyn ClientHost, state: &mut State, target: &str, mut point: Waypoint) -> Result<(), String> {
    let mut saved = dimension(host, state, target)?;
    if saved.waypoints.iter().filter(|p| !p.death).count() >= MAX_POINTS {
        return Err(super::gui::tr(host, "error_limit"));
    }
    point.id = next_id(host, &saved)?;
    saved.waypoints.push(point);
    save_dimension(host, state, target, saved)
}

fn record(host: &dyn ClientHost, state: &mut State, spot: &Spot) -> Result<u64, String> {
    let mut index = index(host, state)?;
    let order = index.next.max(1);
    let next = order.checked_add(1).ok_or_else(|| super::gui::tr(host, "error_death_counter"))?;
    let mut saved = dimension(host, state, &spot.dimension)?;
    // Recover a partial write without adding the same death twice.
    if !saved.waypoints.iter().chain(&saved.deleted).any(|point| matches(point, order)) {
        let id = next_id(host, &saved)?;
        saved.waypoints.push(Waypoint {
            id, name: super::gui::tr(host, "death_name").replace("{number}", &order.to_string()),
            pos: spot.pos, color: RED, size: default_size(), icon: "cross".into(),
            hidden: false, archived: false, death: true, death_order: order,
        });
        save_dimension(host, state, &spot.dimension, saved)?;
    }
    index.next = next;
    index.marks.push(Mark { order, dimension: spot.dimension.clone() });
    save_index(host, state, &index)?;
    Ok(order)
}

fn correct(host: &dyn ClientHost, state: &mut State, order: u64, from: &str, spot: &Spot) -> Result<(), String> {
    let mut index = index(host, state)?;
    let Some(mark) = index.marks.iter_mut().find(|mark| mark.order == order) else { return Ok(()) };
    let mut source = dimension(host, state, from)?;
    if from == spot.dimension {
        if let Some(stored) = source.waypoints.iter_mut().find(|p| matches(p, order)) {
            stored.pos = spot.pos;
            save_dimension(host, state, from, source)?;
        }
        return Ok(());
    }
    let mut target = dimension(host, state, &spot.dimension)?;
    let original = source.waypoints.iter().find(|p| matches(p, order)).cloned();
    if let Some(stored) = target.waypoints.iter_mut().find(|p| matches(p, order)) {
        stored.pos = spot.pos;
    } else if let Some(mut point) = original {
        point.id = next_id(host, &target)?;
        point.pos = spot.pos;
        target.waypoints.push(point);
    } else {
        return Ok(()); // Renamed or deleted while awaiting the respawn packet.
    }
    save_dimension(host, state, &spot.dimension, target)?;
    mark.dimension = spot.dimension.clone();
    save_index(host, state, &index)?;
    // The job retains the original dimension, so a failed removal is retried
    // even after the index has already moved to the corrected dimension.
    source.waypoints.retain(|p| !matches(p, order));
    save_dimension(host, state, from, source)
}

fn expire_count(live: usize) -> usize { live.saturating_sub(KEEP) }
fn cleanup(host: &dyn ClientHost, state: &mut State) -> Result<(), String> {
    let mut index = index(host, state)?;
    let mut live = Vec::new();
    for mark in &index.marks {
        let saved = dimension(host, state, &mark.dimension)?;
        if saved.waypoints.iter().chain(&saved.deleted).any(|p| matches(p, mark.order)) { live.push(mark.clone()); }
    }
    let expire = expire_count(live.len());
    for mark in live.iter().take(expire) {
        let mut saved = dimension(host, state, &mark.dimension)?;
        saved.waypoints.retain(|p| !matches(p, mark.order));
        saved.deleted.retain(|p| !matches(p, mark.order));
        save_dimension(host, state, &mark.dimension, saved)?;
    }
    index.marks = live.into_iter().skip(expire).collect();
    save_index(host, state, &index)
}

fn write_job(host: &dyn ClientHost, state: &mut State, job: &mut DeathJob) -> Result<bool, String> {
    let dirty = job.order.is_none() || job.written.as_ref() != Some(&job.latest);
    if job.order.is_none() {
        job.order = Some(record(host, state, &job.initial)?);
        job.written = Some(job.initial.clone());
    }
    if job.written.as_ref() != Some(&job.latest) {
        correct(host, state, job.order.ok_or_else(|| super::gui::tr(host, "error_death_number"))?, &job.initial.dimension, &job.latest)?;
        job.written = Some(job.latest.clone());
    }
    Ok(dirty)
}

pub(super) fn tick(host: &dyn ClientHost, state: &mut State) {
    let Some(player) = host.local_player() else { return };
    let health = host.living(player.entity()).and_then(|living| living.health(host));
    let dead = health.filter(|n| n.is_finite()).map(|n| n <= 0.0);
    let known = player.last_death_location(host).map(|location| {
        let pos = location.pos();
        Spot { dimension: location.dimension().to_string(), pos: [pos.x, pos.y, pos.z] }
    });
    let here = state.player_pos.filter(|p| p.iter().all(|v| v.is_finite())).map(|pos| Spot {
        dimension: state.current_dimension.clone(), pos: pos.map(|v| v.floor() as i32),
    });
    state.deaths.observe(dead, known, here);
    let count = state.deaths.jobs.len();
    for _ in 0..count {
        let Some(mut job) = state.deaths.jobs.pop_front() else { break };
        match write_job(host, state, &mut job) {
            Ok(dirty) => state.deaths.cleanup |= dirty,
            Err(error) => {
                state.status = error;
                state.deaths.jobs.push_front(job);
                return;
            }
        }
        if state.deaths.awaiting == Some(job.token) { state.deaths.jobs.push_back(job); }
    }
    if state.deaths.cleanup {
        match cleanup(host, state) {
            Ok(()) => state.deaths.cleanup = false,
            Err(error) => state.status = error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spot(x: i32) -> Spot { Spot { dimension: super::super::OVERWORLD.into(), pos: [x, 64, -2] } }
    #[test]
    fn login_is_baseline_repeated_dead_ticks_are_not_new_deaths() {
        let mut tracker = DeathTracker::default();
        tracker.observe(Some(false), Some(spot(1)), Some(spot(1)));
        assert!(tracker.jobs.is_empty());
        tracker.observe(Some(true), Some(spot(1)), Some(spot(1)));
        tracker.observe(Some(true), Some(spot(1)), Some(spot(1)));
        assert_eq!(tracker.jobs.len(), 1);
        tracker.observe(Some(false), Some(spot(1)), Some(spot(1)));
        tracker.observe(Some(true), Some(spot(1)), Some(spot(1)));
        assert_eq!(tracker.jobs.len(), 2);
    }
    #[test]
    fn respawn_corrects_one_job_even_while_its_write_is_pending() {
        let mut tracker = DeathTracker::default();
        tracker.observe(Some(false), None, Some(spot(1)));
        tracker.observe(Some(true), None, Some(spot(1)));
        tracker.observe(Some(false), Some(spot(2)), Some(spot(100)));
        assert_eq!(tracker.jobs.len(), 1);
        assert_eq!(tracker.jobs[0].initial, spot(1));
        assert_eq!(tracker.jobs[0].latest, spot(2));
        assert_eq!(tracker.awaiting, None);
    }
    #[test]
    fn next_death_cannot_correct_the_previous_death_at_the_same_block() {
        let mut tracker = DeathTracker::default();
        tracker.observe(Some(false), Some(spot(1)), Some(spot(1)));
        tracker.observe(Some(true), Some(spot(1)), Some(spot(1)));
        tracker.observe(Some(false), Some(spot(1)), Some(spot(1)));
        tracker.observe(Some(true), Some(spot(1)), Some(spot(1)));
        tracker.observe(Some(false), Some(spot(2)), Some(spot(100)));
        assert_eq!(tracker.jobs.len(), 2);
        assert_eq!(tracker.jobs[0].latest, spot(1));
        assert_eq!(tracker.jobs[1].latest, spot(2));
    }
    #[test]
    fn immediate_respawn_is_recorded_once() {
        let mut tracker = DeathTracker::default();
        tracker.observe(Some(false), None, Some(spot(1)));
        tracker.observe(Some(false), Some(spot(2)), Some(spot(100)));
        tracker.observe(Some(false), Some(spot(2)), Some(spot(100)));
        assert_eq!(tracker.jobs.len(), 1);
    }
    #[test]
    fn rename_exempts_death_from_retention() {
        let saved: SavedData = serde_json::from_str(r#"{"waypoints":[{"id":1,"name":"Home","pos":[1,2,3],"death":false,"death_order":7}]}"#).unwrap();
        assert!(!matches(&saved.waypoints[0], 7));
        let mut points: Vec<Waypoint> = (1..=7).map(|order| Waypoint { id: order, name: format!("Death {order}"), pos: [0;3], color: RED,
            size: 1.0, icon: "cross".into(), hidden: false, archived: false, death: true, death_order: order }).collect();
        points[0].death = false;
        let live: Vec<u64> = points.iter().filter(|p| p.death).map(|p| p.death_order).collect();
        for order in live.iter().take(expire_count(live.len())) { points.retain(|p| !matches(p, *order)); }
        assert_eq!(points.iter().filter(|p| p.death).count(), 5);
        assert!(points.iter().any(|p| p.id == 1));
        assert!(!points.iter().any(|p| p.id == 2));
    }
    #[test]
    fn old_saved_waypoints_load_without_death_metadata() {
        let saved: SavedData = serde_json::from_str(r#"{"waypoints":[{"id":1,"name":"Home","pos":[1,2,3]}]}"#).unwrap();
        assert!(!saved.waypoints[0].death);
        assert_eq!(saved.waypoints[0].death_order, 0);
    }
}
