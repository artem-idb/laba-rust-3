use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};


#[derive(Debug, Clone)]
pub struct Stats {
    started_at: u64,
    total_requests: u64,
    active_connections: i64,
    pending_in_queue: i64,
    requests_by_path: HashMap<String, u64>,
    worker_jobs: HashMap<usize, u64>,
    errors: u64,
}

impl Stats {
    fn new() -> Self {
        Stats {
            started_at: unix_now(),
            total_requests: 0,
            active_connections: 0,
            pending_in_queue: 0,
            requests_by_path: HashMap::new(),
            worker_jobs: HashMap::new(),
            errors: 0,
        }
    }
    fn uptime_secs(&self) -> u64 {
        unix_now().saturating_sub(self.started_at)
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}


type Job = Box<dyn FnOnce() + Send + 'static>;

enum Message {
    NewJob(Job),
    Terminate,
}

struct Worker {
    #[allow(dead_code)]
    id: usize,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    fn new(
        id: usize,
        receiver: Arc<Mutex<mpsc::Receiver<Message>>>,
        stats: Arc<Mutex<Stats>>,
    ) -> Worker {
        let thread = thread::spawn(move || loop {
            let message = receiver.lock().unwrap().recv().unwrap();
            match message {
                Message::NewJob(job) => {
                    {
                        let mut s = stats.lock().unwrap();
                        s.pending_in_queue -= 1;
                        s.active_connections += 1;
                        *s.worker_jobs.entry(id).or_insert(0) += 1;
                    }
                    let start = Instant::now();
                    job();
                    let elapsed = start.elapsed();
                    {
                        let mut s = stats.lock().unwrap();
                        s.active_connections -= 1;
                    }
                    println!(
                        "  [worker {:>2}] done  {:.1}ms",
                        id,
                        elapsed.as_secs_f64() * 1000.0
                    );
                }
                Message::Terminate => {
                    println!("  [worker {:>2}] stopped", id);
                    break;
                }
            }
        });
        Worker { id, thread: Some(thread) }
    }
}

pub struct ThreadPool {
    workers: Vec<Worker>,
    sender: mpsc::Sender<Message>,
}

impl ThreadPool {
    pub fn new(size: usize, stats: Arc<Mutex<Stats>>) -> ThreadPool {
        assert!(size > 0);
        let (sender, receiver) = mpsc::channel::<Message>();
        let receiver = Arc::new(Mutex::new(receiver));
        let workers = (0..size)
            .map(|id| Worker::new(id, Arc::clone(&receiver), Arc::clone(&stats)))
            .collect();
        ThreadPool { workers, sender }
    }
    pub fn execute<F: FnOnce() + Send + 'static>(&self, f: F) {
        self.sender.send(Message::NewJob(Box::new(f))).unwrap();
    }
}

impl Drop for ThreadPool {
    fn drop(&mut self) {
        println!("\n  [pool] sending Terminate to all workers...");
        for _ in &self.workers {
            self.sender.send(Message::Terminate).unwrap();
        }
        for w in &mut self.workers {
            if let Some(t) = w.thread.take() { t.join().unwrap(); }
        }
        println!("  [pool] all threads joined. Bye!");
    }
}

fn route(path: &str, stats: &Arc<Mutex<Stats>>) -> (&'static str, &'static str, String) {
    match path {
        "/" => ("200 OK", "text/html", page_home()),
        "/echo" => ("200 OK", "text/plain", "pong\n".to_string()),
        "/slow" => {
            thread::sleep(Duration::from_secs(7));
            ("200 OK", "text/html", page_slow(7))
        }
        "/slow2" => {
            thread::sleep(Duration::from_secs(2));
            ("200 OK", "text/html", page_slow(2))
        }
        "/status" => ("200 OK", "application/json", status_json(stats)),
        "/status/pretty" => ("200 OK", "text/html", page_status(stats)),
        "/crash" => ("500 Internal Server Error", "text/plain", "Simulated 500 error\n".to_string()),
        _ => ("404 Not Found", "text/html", page_404(path)),
    }
}


fn handle_connection(mut stream: TcpStream, stats: Arc<Mutex<Stats>>) {
    let buf_reader = BufReader::new(&stream);
    let http_request: Vec<String> = buf_reader
        .lines()
        .map(|r| r.unwrap_or_default())
        .take_while(|line| !line.is_empty())
        .collect();

    if http_request.is_empty() {
        stats.lock().unwrap().errors += 1;
        return;
    }

    let parts: Vec<&str> = http_request[0].split_whitespace().collect();
    let (method, path) = if parts.len() >= 2 { (parts[0], parts[1]) } else { ("GET", "/") };

    {
        let mut s = stats.lock().unwrap();
        s.total_requests += 1;
        *s.requests_by_path.entry(path.to_string()).or_insert(0) += 1;
    }

    let (active, pending) = {
        let s = stats.lock().unwrap();
        (s.active_connections, s.pending_in_queue)
    };
    println!("  {:>6}  {:<22} active={active} pending={pending}", method, path);

    let (status, ct, body) = route(path, &stats);
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ct}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(), body
    );

    if let Err(e) = stream.write_all(response.as_bytes()) {
        eprintln!("  [err] write: {e}");
        stats.lock().unwrap().errors += 1;
    }
}

fn status_json(stats: &Arc<Mutex<Stats>>) -> String {
    let s = stats.lock().unwrap();
    let uptime = s.uptime_secs();

    let mut wlist: Vec<(usize, u64)> = s.worker_jobs.iter().map(|(&k, &v)| (k, v)).collect();
    wlist.sort_by_key(|(id, _)| *id);
    let workers_json = wlist.iter()
        .map(|(id, j)| format!("    {{\"id\":{id},\"jobs_done\":{j}}}"))
        .collect::<Vec<_>>().join(",\n");

    let mut paths: Vec<(&String, &u64)> = s.requests_by_path.iter().collect();
    paths.sort_by(|a, b| b.1.cmp(a.1));
    let paths_json = paths.iter()
        .map(|(p, c)| format!("    {{\"{p}\":{c}}}"))
        .collect::<Vec<_>>().join(",\n");

    format!(
        "{{\n  \"uptime_seconds\": {uptime},\n  \"total_requests\": {},\n  \"active_connections\": {},\n  \"pending_in_queue\": {},\n  \"errors\": {},\n  \"pool_size\": 4,\n  \"workers\": [\n{workers_json}\n  ],\n  \"requests_by_path\": [\n{paths_json}\n  ]\n}}",
        s.total_requests, s.active_connections, s.pending_in_queue, s.errors
    )
}

fn page_home() -> String { r#"<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8"><title>Rust Server</title>
<style>body{font-family:monospace;background:#0d1117;color:#c9d1d9;padding:2rem;line-height:1.7}
h1{color:#58a6ff;margin-top:0}table{border-collapse:collapse;width:100%}
td,th{border:1px solid #30363d;padding:6px 12px}th{background:#161b22;color:#8b949e}
code{background:#161b22;padding:2px 6px;border-radius:4px;color:#79c0ff}
.g{color:#3fb950}.o{color:#f0883e}.r{color:#f85149}</style></head><body>
<h1>Rust Multithreaded Web Server v2</h1>
</table>
  <tr><th>Маршрут</th><th>Описание</th></tr>
  <tr><td><code>GET /</code></td><td>Эта страница</td></tr>
  <tr><td><code>GET /echo</code></td><td class="g">→ pong (plain-text)</td></tr>
  <tr><td><code>GET /slow</code></td><td class="o">→ задержка 7 сек</td></tr>
  <tr><td><code>GET /slow2</code></td><td class="o">→ задержка 2 сек</td></tr>
  <tr><td><code>GET /status</code></td><td class="g">→ JSON статистика</td></tr>
  <tr><td><code>GET /status/pretty</code></td><td class="g">→ HTML дашборд (auto-refresh)</td></tr>
  <tr><td><code>GET /crash</code></td><td class="r">→ 500 ошибка</td></tr>
  <tr><td><code>GET /anything</code></td><td class="r">→ 404</td></tr>
</table>
<p>Дашборд: <a href="/status/pretty" style="color:#58a6ff">/status/pretty</a>
 &nbsp;|&nbsp; JSON: <a href="/status" style="color:#58a6ff">/status</a></p>
</body></html>"#.to_string()
}

fn page_slow(secs: u64) -> String {
    format!(r#"<!DOCTYPE html><html lang="ru"><head><meta charset="utf-8">
<style>body{{font-family:monospace;background:#0d1117;color:#c9d1d9;padding:2rem}}h1{{color:#f0883e}}</style>
</head><body><h1>Задержка {secs} сек — выполнено</h1>
<p>Остальные воркеры не ждали.</p>
<a href="/" style="color:#58a6ff">← назад</a></body></html>"#)
}

fn page_404(path: &str) -> String {
    format!(r#"<!DOCTYPE html><html lang="ru"><head><meta charset="utf-8">
<style>body{{font-family:monospace;background:#0d1117;color:#c9d1d9;padding:2rem}}h1{{color:#f85149}}</style>
</head><body><h1>404 — Не найдено</h1><p>Маршрут <code>{path}</code> не существует.</p>
<a href="/" style="color:#58a6ff">← назад</a></body></html>"#)
}

fn page_status(stats: &Arc<Mutex<Stats>>) -> String {
    let s = stats.lock().unwrap();
    let uptime = s.uptime_secs();

    let mut ids: Vec<usize> = s.worker_jobs.keys().cloned().collect();
    ids.sort();
    let worker_rows: String = ids.iter().map(|id| {
        let jobs = s.worker_jobs[id];
        format!("<tr><td>Worker {id}</td><td>{jobs}</td></tr>")
    }).collect();

    let mut paths: Vec<(&String, &u64)> = s.requests_by_path.iter().collect();
    paths.sort_by(|a, b| b.1.cmp(a.1));
    let path_rows: String = paths.iter().map(|(p, c)| {
        format!("<tr><td><code>{p}</code></td><td>{c}</td></tr>")
    }).collect();

    let total = s.total_requests;
    let active = s.active_connections;
    let pending = s.pending_in_queue;
    let errors = s.errors;

    format!(r#"<!DOCTYPE html><html lang="ru"><head><meta charset="utf-8">
<meta http-equiv="refresh" content="1"><title>Status</title>
<style>
  body{{font-family:monospace;background:#0d1117;color:#c9d1d9;padding:2rem;margin:0;line-height:1.6}}
  h1{{color:#3fb950;margin-top:0}}h2{{color:#58a6ff;font-size:1rem;margin:1.5rem 0 .4rem}}
  .grid{{display:grid;grid-template-columns:repeat(4,1fr);gap:10px;margin-bottom:1.5rem}}
  .card{{background:#161b22;border:1px solid #30363d;border-radius:8px;padding:.8rem;text-align:center}}
  .num{{font-size:2rem;font-weight:bold;color:#58a6ff}}
  .active .num{{color:#3fb950}}.pending .num{{color:#f0883e}}.err .num{{color:#f85149}}
  .lbl{{font-size:.7rem;color:#8b949e;margin-top:2px}}
  table{{border-collapse:collapse;width:100%}}td,th{{border:1px solid #30363d;padding:5px 10px}}
  th{{background:#161b22;color:#8b949e}}code{{color:#79c0ff}}
  .note{{color:#484f58;font-size:.75rem;margin-top:1rem}}
</style></head><body>
<h1>Server Status</h1>
<div class="grid">
  <div class="card"><div class="num">{uptime}s</div><div class="lbl">uptime</div></div>
  <div class="card"><div class="num">{total}</div><div class="lbl">total requests</div></div>
  <div class="card active"><div class="num">{active}</div><div class="lbl">active connections</div></div>
  <div class="card pending"><div class="num">{pending}</div><div class="lbl">pending in queue</div></div>
</div>
<div class="grid" style="grid-template-columns:1fr 1fr">
  <div>
    <h2>Воркеры</h2>
    <table><tr><th>Поток</th><th>Задач</th></tr>{worker_rows}</table>
  </div>
  <div>
    <h2>Маршруты</h2>
    <table><tr><th>Path</th><th>Запросов</th></tr>{path_rows}</table>
  </div>
</div>
<p class="note">errors: {errors} &nbsp;|&nbsp; pool: 4 workers &nbsp;|&nbsp; auto-refresh каждые 2 сек
&nbsp;|&nbsp; <a href="/status" style="color:#484f58">JSON</a></p>
</body></html>"#)
}


fn main() {
    let addr = "127.0.0.1:7878";
    let listener = TcpListener::bind(addr).expect("Не удалось привязаться к адресу");

    let stats: Arc<Mutex<Stats>> = Arc::new(Mutex::new(Stats::new()));
    let pool = ThreadPool::new(4, Arc::clone(&stats));

    println!("╔══════════════════════════════════════════╗");
    println!("║      Rust Multithreaded Server  v2       ║");
    println!("╠══════════════════════════════════════════╣");
    println!("║  http://{}                               ║", addr);
    println!("║  Воркеров: 4  │  Ctrl+C — стоп           ║");
    println!("║  Дашборд:  /status/pretty                ║");
    println!("╚══════════════════════════════════════════╝");
    println!();
    println!("  {:>6}  {:<22}  active / pending", "METHOD", "PATH");
    println!("  {}", "─".repeat(52));

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let stats_clone = Arc::clone(&stats);
                { stats.lock().unwrap().pending_in_queue += 1; }
                pool.execute(move || handle_connection(stream, stats_clone));
            }
            Err(e) => {
                eprintln!("  [err] accept: {e}");
                stats.lock().unwrap().errors += 1;
            }
        }
    }
}