//! Database CRUD operations
//!
//! Provides DataBase struct wrapping SQLite connection, supports job CRUD operations.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use nix::unistd::Uid;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    db::{migrate::prepare_db, schema::initialize_db},
    types::{GpuSelection, Job, JobStatus},
};

/// Get current Unix timestamp
///
/// # Returns
///
/// Current Unix timestamp in seconds
fn now_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Database struct
pub(crate) struct DataBase {
    /// SQLite connection
    conn: Connection,
}

/// Database connection pool type alias
pub(crate) type DbPool = Arc<Mutex<DataBase>>;

impl DataBase {
    /// Open (or create) database, run migrations, return thread-safe connection handle
    ///
    /// # Arguments
    ///
    /// * `db_path` - Database file path
    ///
    /// # Returns
    ///
    /// Thread-safe database connection pool
    pub(crate) fn open(db_path: &Path) -> Result<DbPool, String> {
        let exists = db_path
            .try_exists()
            .map_err(|error| format!("Failed to inspect database: {error}"))?;
        let mut conn = Connection::open(db_path)
            .map_err(|error| format!("Failed to open database: {error}"))?;
        if exists {
            prepare_db(&mut conn)?;
        } else {
            initialize_db(&mut conn)
                .map_err(|error| format!("Failed to initialize database: {error}"))?;
        }

        // Enable WAL mode: allows concurrent reads, reduces write lock contention
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|error| format!("Failed to enable WAL: {error}"))?;
        // Enable foreign key constraints: ensures referential integrity for job dependencies
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(|error| format!("Failed to enable foreign keys: {error}"))?;

        Ok(Arc::new(Mutex::new(DataBase { conn })))
    }

    /// Mark jobs left running by an earlier daemon as failed.
    ///
    /// # Returns
    ///
    /// Success after all stale running records have been updated.
    pub(crate) fn recover_running(&self) -> rusqlite::Result<()> {
        for job in self.get_jobs_by_status(JobStatus::Running)? {
            self.update_status(job.id, JobStatus::Failed, None)?;
        }

        Ok(())
    }

    /// Insert a job and its prerequisite relationships
    ///
    /// # Arguments
    ///
    /// * `dependencies` - Prerequisite job IDs
    /// * `job` - Job struct to insert and initialize
    /// * `hold` - Create the job in a held state unless a dependency has failed
    ///
    /// # Returns
    ///
    /// Insert result, Ok(()) on success, error message on failure
    pub(crate) fn insert_job_with_dependencies(
        &self,
        dependencies: &[usize],
        job: &mut Job,
        hold: bool,
    ) -> Result<(), String> {
        let transaction = self
            .conn
            .unchecked_transaction()
            .map_err(|error| error.to_string())?;
        let mut failed_dependency = false;
        let mut remaining_dependencies = 0;

        for &dependency in dependencies {
            if dependency == job.id {
                return Err(format!("Job {} cannot depend on itself", job.id));
            }

            let status = transaction
                .query_row(
                    "SELECT status FROM jobs WHERE id = ?1",
                    params![dependency as i64],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Dependency job {} not found", dependency))?;
            match JobStatus::from_str(&status) {
                JobStatus::Completed => {}
                JobStatus::Cancelled | JobStatus::Failed => failed_dependency = true,
                _ => remaining_dependencies += 1,
            }
        }

        job.remaining_dependencies = remaining_dependencies;
        job.status = if failed_dependency {
            job.end_time = Some(now_timestamp());
            JobStatus::Failed
        } else if hold {
            JobStatus::Held
        } else if remaining_dependencies == 0 {
            JobStatus::Pending
        } else {
            JobStatus::Blocked
        };

        let command_json = serde_json::to_string(&job.command).map_err(|e| e.to_string())?;
        let allowed_gpus_json =
            serde_json::to_string(&job.allowed_gpus).map_err(|e| e.to_string())?;
        let allocated_gpus_json = job
            .allocated_gpus
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| e.to_string())?;
        let envs_json = serde_json::to_string(&job.envs).map_err(|e| e.to_string())?;
        transaction
            .execute(
                "INSERT INTO jobs (id, name, status, uid, username, command, allowed_gpus, allocated_gpus, required_gpus, envs, log_path, tty, cwd, remaining_dependencies, start_time, end_time)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                job.id as i64,
                job.name,
                job.status.as_str(),
                job.uid.as_raw() as i64,
                job.username,
                command_json,
                allowed_gpus_json,
                allocated_gpus_json,
                job.required_gpus as i64,
                envs_json,
                job.log_path,
                job.tty,
                job.cwd,
                job.remaining_dependencies as i64,
                job.start_time,
                job.end_time,
            ],
            )
            .map_err(|e| e.to_string())?;
        for &dependency in dependencies {
            transaction
                .execute(
                    "INSERT INTO job_dependencies (job_id, depends_on) VALUES (?1, ?2)",
                    params![job.id as i64, dependency as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        transaction.commit().map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Delete jobs by IDs
    ///
    /// # Arguments
    ///
    /// * `ids` - List of job IDs to delete
    ///
    /// # Returns
    ///
    /// Number of deleted jobs on success, error message on failure
    pub(crate) fn delete_jobs(&self, ids: &[usize]) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let placeholders: String = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!("DELETE FROM jobs WHERE id IN ({})", placeholders);
        let params: Vec<i64> = ids.iter().map(|&id| id as i64).collect();

        self.conn
            .execute(&sql, rusqlite::params_from_iter(&params))
            .map_err(|e| e.to_string())
    }

    /// Get job IDs by statuses
    ///
    /// # Arguments
    ///
    /// * `statuses` - List of job statuses to filter
    ///
    /// # Returns
    ///
    /// Job list, `Ok(Vec<Job>)` on success, error message on failure
    pub(crate) fn get_jobs_by_statuses(&self, statuses: &[JobStatus]) -> Result<Vec<Job>, String> {
        let placeholders: String = statuses.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let condition = format!("WHERE status IN ({}) ORDER BY id ASC", placeholders);
        let status_strs: Vec<&str> = statuses.iter().map(|s| s.as_str()).collect();

        self.query_jobs(&condition, rusqlite::params_from_iter(&status_strs))
            .map_err(|e| e.to_string())
    }

    /// Update job status and persist allocated GPUs when starting a job.
    ///
    /// Automatically maintains timestamps and prerequisite state transitions.
    ///
    /// # Arguments
    ///
    /// * `job_id` - Job ID
    /// * `status` - New job status
    /// * `allocated_gpus` - GPU IDs allocated when the job starts, or None for other status changes
    ///
    /// # Returns
    ///
    /// Update result, Ok(()) on success, error message on failure
    pub(crate) fn update_status(
        &self,
        job_id: usize,
        status: JobStatus,
        allocated_gpus: Option<&[usize]>,
    ) -> rusqlite::Result<()> {
        let now = now_timestamp();

        match status {
            JobStatus::Pending => {
                self.conn.execute(
                    "UPDATE jobs SET status = CASE
                        WHEN status = 'held' AND remaining_dependencies > 0 THEN 'blocked'
                        ELSE 'pending'
                     END WHERE id = ?1",
                    params![job_id as i64],
                )?;
            }
            JobStatus::Running => {
                let allocated_gpus = allocated_gpus.ok_or_else(|| {
                    rusqlite::Error::InvalidParameterName(
                        "running job requires allocated GPUs".to_string(),
                    )
                })?;
                let allocated_gpus = serde_json::to_string(allocated_gpus)
                    .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
                self.conn.execute(
                    "UPDATE jobs SET status = 'running', allocated_gpus = ?1, start_time = ?2 WHERE id = ?3",
                    params![allocated_gpus, now, job_id as i64],
                )?;
            }
            JobStatus::Completed => {
                let transaction = self.conn.unchecked_transaction()?;
                let updated = transaction.execute(
                    "UPDATE jobs SET status = 'completed', end_time = ?1 WHERE id = ?2",
                    params![now, job_id as i64],
                )?;

                if updated > 0 {
                    transaction.execute(
                        "UPDATE jobs
                         SET remaining_dependencies = remaining_dependencies - 1,
                             status = CASE
                                 WHEN remaining_dependencies = 1 AND status = 'blocked' THEN 'pending'
                                 ELSE status
                             END
                         WHERE id IN (
                             SELECT job_id
                             FROM job_dependencies
                             WHERE depends_on = ?1
                         )",
                        params![job_id as i64],
                    )?;
                }

                transaction.commit()?;
            }
            JobStatus::Cancelled | JobStatus::Failed => {
                let transaction = self.conn.unchecked_transaction()?;
                let updated = transaction.execute(
                    "UPDATE jobs SET status = ?1, end_time = ?2 WHERE id = ?3",
                    params![status.as_str(), now, job_id as i64],
                )?;

                if updated > 0 {
                    transaction.execute(
                        "WITH RECURSIVE descendants(id) AS (
                             SELECT job_id
                             FROM job_dependencies
                             WHERE depends_on = ?1
                             UNION
                             SELECT dependency.job_id
                             FROM job_dependencies dependency
                             JOIN descendants
                               ON dependency.depends_on = descendants.id
                         )
                         UPDATE jobs
                         SET status = 'failed',
                             end_time = ?2
                         WHERE id IN (SELECT id FROM descendants)",
                        params![job_id as i64, now],
                    )?;
                }

                transaction.commit()?;
            }
            JobStatus::Unknown | JobStatus::Held | JobStatus::Blocked => {
                self.conn.execute(
                    "UPDATE jobs SET status = ?1 WHERE id = ?2",
                    params![status.as_str(), job_id as i64],
                )?;
            }
        }

        Ok(())
    }

    /// Get jobs matching optional owner and name filters, ordered by ID ascending.
    ///
    /// # Arguments
    ///
    /// * `uid` - Restrict results to an owner, or None for all owners
    /// * `name` - Optional case-sensitive literal name substring
    /// * `limit` - Limit number of jobs returned, None for all
    ///
    /// # Returns
    ///
    /// Job list, `Ok(Vec<Job>)` on success, error message on failure
    pub(crate) fn get_jobs(
        &self,
        uid: Option<Uid>,
        name: Option<&str>,
        limit: Option<usize>,
    ) -> rusqlite::Result<Vec<Job>> {
        let mut filters = Vec::new();
        let mut values = Vec::new();
        if let Some(uid) = uid {
            filters.push("uid = ?");
            values.push(rusqlite::types::Value::Integer(i64::from(uid.as_raw())));
        }
        if let Some(name) = name {
            filters.push("instr(name, ?) > 0");
            values.push(rusqlite::types::Value::Text(name.to_string()));
        }
        let mut condition = String::new();
        if !filters.is_empty() {
            condition.push_str("WHERE ");
            condition.push_str(&filters.join(" AND "));
            condition.push(' ');
        }
        condition.push_str("ORDER BY id DESC LIMIT ?");
        let limit = limit
            .map(|value| i64::try_from(value).unwrap_or(i64::MAX))
            .unwrap_or(-1);
        values.push(rusqlite::types::Value::Integer(limit));
        let mut jobs = self.query_jobs(&condition, rusqlite::params_from_iter(values))?;
        jobs.reverse();
        Ok(jobs)
    }

    /// Query single job by ID
    ///
    /// # Arguments
    ///
    /// * `job_id` - Job ID
    ///
    /// # Returns
    ///
    /// Query result, `Ok(Some(Job))` or `Ok(None)` on success, error message on failure
    pub(crate) fn get_job_by_id(&self, job_id: usize) -> rusqlite::Result<Option<Job>> {
        let condition = "WHERE id = ?1";
        let mut rows = self.query_jobs(condition, params![job_id as i64])?;

        Ok(rows.pop())
    }

    /// Get job count in queue
    ///
    /// # Returns
    ///
    /// Job count, Ok(count) on success, error message on failure
    pub(crate) fn get_job_count(&self) -> rusqlite::Result<i64> {
        self.conn
            .query_row("SELECT COUNT(*) FROM jobs", [], |row| row.get(0))
    }

    /// Get max job ID
    ///
    /// # Returns
    ///
    /// Max ID, returns 0 if no jobs
    pub(crate) fn get_max_id(&self) -> rusqlite::Result<usize> {
        self.conn
            .query_row("SELECT MAX(id) FROM jobs", [], |row| {
                row.get::<_, Option<i64>>(0)
            })
            .map(|id: Option<i64>| id.unwrap_or(0) as usize)
    }

    /// Get jobs by status
    ///
    /// # Arguments
    ///
    /// * `status` - Job status
    ///
    /// # Returns
    ///
    /// Job list, `Ok(Vec<Job>)` on success, error message on failure
    pub(crate) fn get_jobs_by_status(&self, status: JobStatus) -> rusqlite::Result<Vec<Job>> {
        let condition = "WHERE status = ?1 ORDER BY id ASC";

        self.query_jobs(condition, params![status.as_str()])
    }

    /// Get prerequisite job IDs grouped by dependent job ID.
    ///
    /// # Arguments
    ///
    /// * `job_ids` - Dependent job IDs
    ///
    /// # Returns
    ///
    /// Prerequisite IDs grouped by job ID.
    pub(crate) fn get_dependencies_by_job_ids(
        &self,
        job_ids: &[usize],
    ) -> rusqlite::Result<HashMap<usize, Vec<usize>>> {
        if job_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let placeholders = job_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT job_id, depends_on FROM job_dependencies WHERE job_id IN ({}) ORDER BY job_id ASC, depends_on ASC",
            placeholders
        );
        let params = job_ids.iter().map(|&id| id as i64).collect::<Vec<_>>();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(&params), |row| {
            Ok((
                row.get::<_, i64>(0)? as usize,
                row.get::<_, i64>(1)? as usize,
            ))
        })?;
        let mut dependencies = HashMap::new();
        for row in rows {
            let (job_id, depends_on) = row?;
            dependencies
                .entry(job_id)
                .or_insert_with(Vec::new)
                .push(depends_on);
        }

        Ok(dependencies)
    }

    /// Internal generic query function, executes query and maps results to Job struct list
    ///
    /// # Arguments
    ///
    /// * `condition` - SQL condition string (e.g. "WHERE status = ?1 ORDER BY id ASC")
    /// * `params` - Query parameters
    ///
    /// # Returns
    ///
    /// Query result, `Ok(Vec<Job>)` on success, error message on failure
    fn query_jobs<P: rusqlite::Params>(
        &self,
        condition: &str,
        params: P,
    ) -> rusqlite::Result<Vec<Job>> {
        let sql = format!(
            "SELECT id, name, status, uid, username, command, allowed_gpus, allocated_gpus, required_gpus, envs, log_path, tty, cwd, remaining_dependencies, start_time, end_time FROM jobs {}",
            condition
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params, |row| {
            // Extract fields from query result, construct Job struct
            let id_int: i64 = row.get(0)?;
            let name: Option<String> = row.get(1)?;
            let status_str: String = row.get(2)?;
            let status = JobStatus::from_str(&status_str);
            let uid = Uid::from_raw(row.get::<_, i64>(3)? as u32);
            let username: String = row.get(4)?;
            let command_json: String = row.get(5)?;
            let command: Vec<String> = serde_json::from_str(&command_json).unwrap_or_default();
            let allowed_gpus_json: String = row.get(6)?;
            let allowed_gpus: GpuSelection =
                serde_json::from_str(&allowed_gpus_json).unwrap_or(GpuSelection::All);
            let allocated_gpus_json: Option<String> = row.get(7)?;
            let allocated_gpus =
                allocated_gpus_json.map(|json| serde_json::from_str(&json).unwrap_or_default());
            let required_gpus_int: i64 = row.get(8)?;
            let envs_json: String = row.get(9)?;
            let envs: HashMap<String, String> =
                serde_json::from_str(&envs_json).unwrap_or_default();
            let log_path: String = row.get(10)?;
            let tty: bool = row.get(11)?;
            let cwd: String = row.get(12)?;
            let remaining_dependencies: i64 = row.get(13)?;
            let start_time: Option<i64> = row.get(14)?;
            let end_time: Option<i64> = row.get(15)?;

            // Construct and return Job struct
            Ok(Job {
                id: id_int as usize,
                name,
                status,
                uid,
                username,
                command,
                allowed_gpus,
                allocated_gpus,
                required_gpus: required_gpus_int as usize,
                envs,
                log_path,
                tty,
                cwd,
                remaining_dependencies: remaining_dependencies as usize,
                start_time,
                end_time,
            })
        })?;

        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use nix::unistd::Uid;
    use rusqlite::Connection;

    use crate::{
        db::schema::initialize_db,
        types::{GpuSelection, Job, JobStatus},
    };

    use super::DataBase;

    /// Create an in-memory database with the production schema and constraints.
    fn database() -> DataBase {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        initialize_db(&mut conn).unwrap();
        DataBase { conn }
    }

    /// Create a pending job for dependency tests.
    fn job(id: usize) -> Job {
        Job {
            id,
            name: None,
            status: JobStatus::Pending,
            uid: Uid::from_raw(1000),
            username: "user".to_string(),
            command: vec!["true".to_string()],
            allowed_gpus: GpuSelection::All,
            allocated_gpus: None,
            required_gpus: 1,
            envs: HashMap::new(),
            log_path: format!("/tmp/job-{}.log", id),
            tty: false,
            cwd: "/tmp".to_string(),
            remaining_dependencies: 0,
            start_time: None,
            end_time: None,
        }
    }

    /// Insert a test job and return its persisted representation.
    fn insert(db: &DataBase, dependencies: &[usize], id: usize) -> Job {
        let mut job = job(id);
        db.insert_job_with_dependencies(dependencies, &mut job, false)
            .unwrap();
        db.get_job_by_id(id).unwrap().unwrap()
    }

    #[test]
    fn inserts_blocked_job_and_loads_dependencies() {
        let db = database();
        insert(&db, &[], 1);
        let dependent = insert(&db, &[1], 2);

        assert_eq!(dependent.status, JobStatus::Blocked);
        assert_eq!(dependent.remaining_dependencies, 1);
        assert_eq!(
            db.get_dependencies_by_job_ids(&[2]).unwrap().get(&2),
            Some(&vec![1])
        );
    }

    #[test]
    fn rejects_missing_and_duplicate_dependencies() {
        let db = database();
        insert(&db, &[], 1);

        assert!(
            db.insert_job_with_dependencies(&[99], &mut job(2), false)
                .unwrap_err()
                .contains("not found")
        );
        assert!(
            db.insert_job_with_dependencies(&[2], &mut job(2), false)
                .unwrap_err()
                .contains("itself")
        );
        assert!(
            db.insert_job_with_dependencies(&[1, 1], &mut job(2), false)
                .is_err()
        );
    }

    #[test]
    fn held_job_tracks_dependency_changes() {
        let db = database();
        insert(&db, &[], 1);
        let mut held = job(2);
        db.insert_job_with_dependencies(&[1], &mut held, true)
            .unwrap();

        db.update_status(1, JobStatus::Completed, None).unwrap();
        let held = db.get_job_by_id(2).unwrap().unwrap();
        assert_eq!(held.status, JobStatus::Held);
        assert_eq!(held.remaining_dependencies, 0);

        insert(&db, &[], 3);
        let mut dependent = job(4);
        db.insert_job_with_dependencies(&[3], &mut dependent, true)
            .unwrap();
        db.update_status(3, JobStatus::Failed, None).unwrap();
        assert_eq!(
            db.get_job_by_id(4).unwrap().unwrap().status,
            JobStatus::Failed
        );

        let mut new_job = job(5);
        db.insert_job_with_dependencies(&[3], &mut new_job, true)
            .unwrap();
        assert_eq!(new_job.status, JobStatus::Failed);
    }

    #[test]
    fn holding_and_releasing_jobs_updates_status() {
        let db = database();
        insert(&db, &[], 1);
        insert(&db, &[1], 2);
        db.update_status(1, JobStatus::Held, None).unwrap();
        db.update_status(2, JobStatus::Held, None).unwrap();
        db.update_status(1, JobStatus::Pending, None).unwrap();
        db.update_status(2, JobStatus::Pending, None).unwrap();
        assert_eq!(
            db.get_job_by_id(1).unwrap().unwrap().status,
            JobStatus::Pending
        );
        assert_eq!(
            db.get_job_by_id(2).unwrap().unwrap().status,
            JobStatus::Blocked
        );
    }

    #[test]
    fn completing_last_dependency_releases_blocked_job() {
        let db = database();
        insert(&db, &[], 1);
        insert(&db, &[], 2);
        insert(&db, &[1, 2], 3);
        db.update_status(1, JobStatus::Running, Some(&[0])).unwrap();

        db.update_status(1, JobStatus::Completed, None).unwrap();

        let prerequisite = db.get_job_by_id(1).unwrap().unwrap();
        let dependent = db.get_job_by_id(3).unwrap().unwrap();
        assert_eq!(prerequisite.status, JobStatus::Completed);
        assert_eq!(dependent.status, JobStatus::Blocked);
        assert_eq!(dependent.remaining_dependencies, 1);

        db.update_status(2, JobStatus::Running, Some(&[1])).unwrap();
        db.update_status(2, JobStatus::Completed, None).unwrap();
        let dependent = db.get_job_by_id(3).unwrap().unwrap();
        assert_eq!(dependent.status, JobStatus::Pending);
        assert_eq!(dependent.remaining_dependencies, 0);
    }

    #[test]
    fn completed_dependency_does_not_block_new_job() {
        let db = database();
        insert(&db, &[], 1);
        db.update_status(1, JobStatus::Running, Some(&[0])).unwrap();
        db.update_status(1, JobStatus::Completed, None).unwrap();

        let dependent = insert(&db, &[1], 2);
        assert_eq!(dependent.status, JobStatus::Pending);
        assert_eq!(dependent.remaining_dependencies, 0);
    }

    #[test]
    fn persists_allowed_gpus() {
        let db = database();
        let mut job = job(1);
        job.allowed_gpus = GpuSelection::Allowed(vec![0, 2]);

        db.insert_job_with_dependencies(&[], &mut job, false)
            .unwrap();

        assert_eq!(
            db.get_job_by_id(1).unwrap().unwrap().allowed_gpus,
            GpuSelection::Allowed(vec![0, 2])
        );
    }

    #[test]
    fn failed_dependency_fails_blocked_descendants() {
        let db = database();
        insert(&db, &[], 1);
        insert(&db, &[1], 2);
        insert(&db, &[2], 3);

        db.update_status(1, JobStatus::Failed, None).unwrap();

        assert_eq!(
            db.get_job_by_id(1).unwrap().unwrap().status,
            JobStatus::Failed
        );
        assert_eq!(
            db.get_job_by_id(2).unwrap().unwrap().status,
            JobStatus::Failed
        );
        assert_eq!(
            db.get_job_by_id(3).unwrap().unwrap().status,
            JobStatus::Failed
        );
    }

    #[test]
    fn cancelled_dependency_fails_blocked_descendants() {
        let db = database();
        insert(&db, &[], 1);
        insert(&db, &[1], 2);
        insert(&db, &[2], 3);
        let mut held = job(4);
        db.insert_job_with_dependencies(&[1], &mut held, true)
            .unwrap();

        db.update_status(1, JobStatus::Cancelled, None).unwrap();

        assert_eq!(
            db.get_job_by_id(1).unwrap().unwrap().status,
            JobStatus::Cancelled
        );
        assert_eq!(
            db.get_job_by_id(2).unwrap().unwrap().status,
            JobStatus::Failed
        );
        assert_eq!(
            db.get_job_by_id(3).unwrap().unwrap().status,
            JobStatus::Failed
        );
        assert_eq!(
            db.get_job_by_id(4).unwrap().unwrap().status,
            JobStatus::Failed
        );
    }

    #[test]
    fn recovery_fails_running_jobs_and_blocked_descendants() {
        let db = database();
        insert(&db, &[], 1);
        db.update_status(1, JobStatus::Running, Some(&[2])).unwrap();
        insert(&db, &[1], 2);
        insert(&db, &[2], 3);
        let mut held = job(4);
        db.insert_job_with_dependencies(&[], &mut held, true)
            .unwrap();

        db.recover_running().unwrap();
        db.recover_running().unwrap();

        for id in 1..=3 {
            let job = db.get_job_by_id(id).unwrap().unwrap();
            assert_eq!(job.status, JobStatus::Failed);
            assert!(job.end_time.is_some());
        }
        assert_eq!(
            db.get_job_by_id(1).unwrap().unwrap().allocated_gpus,
            Some(vec![2])
        );
        assert_eq!(
            db.get_job_by_id(4).unwrap().unwrap().status,
            JobStatus::Held
        );
    }

    #[test]
    fn deleting_prerequisite_is_restricted() {
        let db = database();
        insert(&db, &[], 1);
        insert(&db, &[1], 2);

        assert!(db.delete_jobs(&[1]).is_err());
        assert_eq!(db.delete_jobs(&[2]).unwrap(), 1);
        assert_eq!(db.delete_jobs(&[1]).unwrap(), 1);
    }

    #[test]
    fn deleting_related_jobs_together_is_allowed() {
        let db = database();
        insert(&db, &[], 1);
        insert(&db, &[1], 2);

        assert_eq!(db.delete_jobs(&[1, 2]).unwrap(), 2);
    }
}
