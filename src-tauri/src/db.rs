use std::path::Path;
use std::sync::Mutex;

use monk_core::{
    build_take_report, DrumLane, DrumMapPreset, ExtraHit, HitResult, TakeReport, TakeSummary,
};
use rusqlite::{params, Connection};

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path).map_err(|e| format!("Ошибка открытия SQLite: {e}"))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS device_calibrations (
                input_device TEXT NOT NULL,
                output_device TEXT NOT NULL,
                latency_ms REAL NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (input_device, output_device)
            );
            CREATE TABLE IF NOT EXISTS takes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                started_at TEXT NOT NULL,
                track_name TEXT NOT NULL,
                preset TEXT NOT NULL,
                start_bar INTEGER NOT NULL,
                end_bar INTEGER NOT NULL,
                speed_ratio REAL NOT NULL,
                tolerance_ms REAL NOT NULL,
                hit_rate REAL NOT NULL,
                mean_offset_ms REAL NOT NULL,
                std_dev_ms REAL NOT NULL,
                total_targets INTEGER NOT NULL,
                missed INTEGER NOT NULL,
                extra_hits_count INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS hit_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                take_id INTEGER NOT NULL REFERENCES takes(id) ON DELETE CASCADE,
                idx INTEGER NOT NULL,
                target_ms REAL NOT NULL,
                bar INTEGER NOT NULL,
                beat_in_bar REAL NOT NULL,
                primary_lane TEXT NOT NULL,
                lanes_json TEXT NOT NULL,
                midi_velocity INTEGER NOT NULL,
                bpm REAL NOT NULL,
                loop_iteration INTEGER NOT NULL,
                detected_ms REAL,
                delta_ms REAL,
                is_hit INTEGER NOT NULL,
                is_missed INTEGER NOT NULL,
                attack_peak_db REAL,
                short_rms_db REAL,
                flux_strength REAL
            );
            CREATE TABLE IF NOT EXISTS extra_hits (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                take_id INTEGER NOT NULL REFERENCES takes(id) ON DELETE CASCADE,
                time_ms REAL NOT NULL,
                bar INTEGER NOT NULL,
                attack_peak_db REAL NOT NULL,
                short_rms_db REAL NOT NULL,
                flux_strength REAL NOT NULL
            );",
        )
        .map_err(|e| format!("Ошибка инициализации схемы SQLite: {e}"))?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn get_calibration(
        &self,
        input_device: &str,
        output_device: &str,
    ) -> Result<Option<f64>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock error")?;
        let mut stmt = conn
            .prepare(
                "SELECT latency_ms FROM device_calibrations WHERE input_device = ?1 AND output_device = ?2",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query(params![input_device, output_device])
            .map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let val: f64 = row.get(0).map_err(|e| e.to_string())?;
            Ok(Some(val))
        } else {
            Ok(None)
        }
    }

    pub fn set_calibration(
        &self,
        input_device: &str,
        output_device: &str,
        latency_ms: f64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock error")?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO device_calibrations (input_device, output_device, latency_ms, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(input_device, output_device)
             DO UPDATE SET latency_ms = excluded.latency_ms, updated_at = excluded.updated_at",
            params![input_device, output_device, latency_ms, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn save_take(&self, report: &TakeReport) -> Result<i64, String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock error")?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let preset_str = serde_json::to_string(&report.preset).unwrap_or_else(|_| "\"superiorDrummer3\"".into());

        tx.execute(
            "INSERT INTO takes (
                started_at, track_name, preset, start_bar, end_bar, speed_ratio,
                tolerance_ms, hit_rate, mean_offset_ms, std_dev_ms, total_targets, missed, extra_hits_count
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                report.started_at,
                report.track_name,
                preset_str,
                report.start_bar,
                report.end_bar,
                report.speed_ratio,
                report.tolerance_ms,
                report.hit_rate,
                report.mean_offset_ms,
                report.std_dev_ms,
                report.total_targets as i64,
                report.missed as i64,
                report.extra_hits_count as i64,
            ],
        )
        .map_err(|e| e.to_string())?;

        let take_id = tx.last_insert_rowid();

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO hit_events (
                        take_id, idx, target_ms, bar, beat_in_bar, primary_lane, lanes_json,
                        midi_velocity, bpm, loop_iteration, detected_ms, delta_ms, is_hit, is_missed,
                        attack_peak_db, short_rms_db, flux_strength
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                )
                .map_err(|e| e.to_string())?;
            for ev in &report.events {
                let primary_json = serde_json::to_string(&ev.primary_lane).unwrap_or_default();
                let lanes_json = serde_json::to_string(&ev.lanes).unwrap_or_else(|_| "[]".into());
                stmt.execute(params![
                    take_id,
                    ev.index as i64,
                    ev.target_ms,
                    ev.bar,
                    ev.beat_in_bar,
                    primary_json,
                    lanes_json,
                    ev.midi_velocity as i64,
                    ev.bpm,
                    ev.loop_iteration as i64,
                    ev.detected_ms,
                    ev.delta_ms,
                    if ev.is_hit { 1 } else { 0 },
                    if ev.is_missed { 1 } else { 0 },
                    ev.attack_peak_db.map(|v| v as f64),
                    ev.short_rms_db.map(|v| v as f64),
                    ev.flux_strength.map(|v| v as f64),
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO extra_hits (take_id, time_ms, bar, attack_peak_db, short_rms_db, flux_strength)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(|e| e.to_string())?;
            for ex in &report.extra_hits {
                stmt.execute(params![
                    take_id,
                    ex.time_ms,
                    ex.bar,
                    ex.attack_peak_db as f64,
                    ex.short_rms_db as f64,
                    ex.flux_strength as f64,
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(take_id)
    }

    pub fn list_takes(&self, limit: usize) -> Result<Vec<TakeSummary>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock error")?;
        let mut stmt = conn
            .prepare(
                "SELECT id, started_at, track_name, start_bar, end_bar, speed_ratio, tolerance_ms,
                        hit_rate, mean_offset_ms, std_dev_ms, total_targets, missed, extra_hits_count
                 FROM takes ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(TakeSummary {
                    id: row.get(0)?,
                    started_at: row.get(1)?,
                    track_name: row.get(2)?,
                    start_bar: row.get(3)?,
                    end_bar: row.get(4)?,
                    speed_ratio: row.get(5)?,
                    tolerance_ms: row.get(6)?,
                    hit_rate: row.get(7)?,
                    mean_offset_ms: row.get(8)?,
                    std_dev_ms: row.get(9)?,
                    total_targets: row.get::<_, i64>(10)? as usize,
                    missed: row.get::<_, i64>(11)? as usize,
                    extra_hits_count: row.get::<_, i64>(12)? as usize,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_take_report(&self, take_id: i64) -> Result<TakeReport, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock error")?;
        let (started_at, track_name, preset_str, start_bar, end_bar, speed_ratio, tolerance_ms): (
            String,
            String,
            String,
            u32,
            u32,
            f64,
            f64,
        ) = conn
            .query_row(
                "SELECT started_at, track_name, preset, start_bar, end_bar, speed_ratio, tolerance_ms
                 FROM takes WHERE id = ?1",
                params![take_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .map_err(|e| format!("Тейк не найден: {e}"))?;

        let preset: DrumMapPreset =
            serde_json::from_str(&preset_str).unwrap_or(DrumMapPreset::SuperiorDrummer3);

        let mut stmt = conn
            .prepare(
                "SELECT idx, target_ms, bar, beat_in_bar, primary_lane, lanes_json, midi_velocity,
                        bpm, loop_iteration, detected_ms, delta_ms, is_hit, is_missed,
                        attack_peak_db, short_rms_db, flux_strength
                 FROM hit_events WHERE take_id = ?1 ORDER BY idx ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![take_id], |row| {
                let primary_str: String = row.get(4)?;
                let lanes_str: String = row.get(5)?;
                let primary_lane: DrumLane =
                    serde_json::from_str(&primary_str).unwrap_or(DrumLane::Other);
                let lanes: Vec<DrumLane> =
                    serde_json::from_str(&lanes_str).unwrap_or_else(|_| vec![primary_lane]);
                Ok(HitResult {
                    index: row.get::<_, i64>(0)? as usize,
                    target_ms: row.get(1)?,
                    bar: row.get(2)?,
                    beat_in_bar: row.get(3)?,
                    primary_lane,
                    lanes,
                    midi_velocity: row.get::<_, i64>(6)? as u8,
                    bpm: row.get(7)?,
                    loop_iteration: row.get::<_, i64>(8)? as u32,
                    detected_ms: row.get(9)?,
                    delta_ms: row.get(10)?,
                    is_hit: row.get::<_, i64>(11)? != 0,
                    is_missed: row.get::<_, i64>(12)? != 0,
                    attack_peak_db: row.get::<_, Option<f64>>(13)?.map(|v| v as f32),
                    short_rms_db: row.get::<_, Option<f64>>(14)?.map(|v| v as f32),
                    flux_strength: row.get::<_, Option<f64>>(15)?.map(|v| v as f32),
                })
            })
            .map_err(|e| e.to_string())?;

        let mut events = Vec::new();
        for r in rows {
            events.push(r.map_err(|e| e.to_string())?);
        }

        let mut ex_stmt = conn
            .prepare(
                "SELECT time_ms, bar, attack_peak_db, short_rms_db, flux_strength
                 FROM extra_hits WHERE take_id = ?1 ORDER BY time_ms ASC",
            )
            .map_err(|e| e.to_string())?;
        let ex_rows = ex_stmt
            .query_map(params![take_id], |row| {
                Ok(ExtraHit {
                    time_ms: row.get(0)?,
                    bar: row.get(1)?,
                    attack_peak_db: row.get::<_, f64>(2)? as f32,
                    short_rms_db: row.get::<_, f64>(3)? as f32,
                    flux_strength: row.get::<_, f64>(4)? as f32,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut extra_hits = Vec::new();
        for r in ex_rows {
            extra_hits.push(r.map_err(|e| e.to_string())?);
        }

        Ok(build_take_report(
            Some(take_id),
            started_at,
            track_name,
            preset,
            start_bar,
            end_bar,
            speed_ratio,
            tolerance_ms,
            events,
            extra_hits,
        ))
    }

    pub fn delete_take(&self, take_id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock error")?;
        conn.execute("DELETE FROM takes WHERE id = ?1", params![take_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_takes(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock error")?;
        conn.execute("DELETE FROM takes", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}
