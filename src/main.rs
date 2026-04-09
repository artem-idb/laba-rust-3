use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;


type Job = Box<dyn FnOnce() + Send + 'static>;
enum Message {
    NewJob(Job),
    Terminate, 
}
struct Worker {
    id: usize,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    fn new(id: usize, receiver: Arc<Mutex<mpsc::Receiver<Message>>>) -> Worker {
        let thread = thread::spawn(move || {
            loop {
                let message = receiver
                    .lock()   
                    .unwrap() 
                    .recv()   
                    .unwrap();

                match message {
                    Message::NewJob(job) => {
                        println!("[Worker {id}] выполняет задачу");
                        job();
                    }
                    Message::Terminate => {
                        println!("[Worker {id}] завершает работу");
                        break;
                    }
                }
            }
        });

        Worker {
            id,
            thread: Some(thread),
        }
    }
}

pub struct ThreadPool {
    workers: Vec<Worker>,
    sender: mpsc::Sender<Message>,
}

impl ThreadPool {
    pub fn new(size: usize) -> ThreadPool {
        assert!(size > 0, "Размер пула должен быть > 0");

        let (sender, receiver) = mpsc::channel::<Message>();
        let receiver = Arc::new(Mutex::new(receiver));

        let mut workers = Vec::with_capacity(size);
        for id in 0..size {
            workers.push(Worker::new(id, Arc::clone(&receiver)));
        }

        ThreadPool { workers, sender }
    }
    pub fn execute<F>(&self, f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let job = Box::new(f);
        self.sender.send(Message::NewJob(job)).unwrap();
    }
}

impl Drop for ThreadPool {
    fn drop(&mut self) {
        println!("[Pool] Отправляем сигнал завершения всем воркерам...");
        for _ in &self.workers {
            self.sender.send(Message::Terminate).unwrap();
        }

        for worker in &mut self.workers {
            println!("[Pool] Ожидаем воркер {}...", worker.id);
            if let Some(thread) = worker.thread.take() {
                thread.join().unwrap();
                
            }
        }
        println!("[Pool] Все потоки завершены.");
    }
}

fn handle_connection(mut stream: TcpStream) {
    let buf_reader = BufReader::new(&stream);

    let http_request: Vec<String> = buf_reader
        .lines()
        .map(|r| r.unwrap())
        .take_while(|line| !line.is_empty())
        .collect();

    if http_request.is_empty() {
        return;
    }

    let request_line = &http_request[0];
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    let (method, path) = if parts.len() >= 2 {
        (parts[0], parts[1])
    } else {
        ("GET", "/")
    };

    println!("[HTTP] {} {}", method, path);

    let (status, body) = match path {
        "/" => ("200 OK", home_page()),
        "/slow" => {
            thread::sleep(Duration::from_secs(3));
            ("200 OK", slow_page())
        }
        "/info" => ("200 OK", info_page()),
        _ => ("404 NOT FOUND", not_found_page()),
    };

    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(response.as_bytes()).unwrap();
}


fn home_page() -> String {
    r#"<!DOCTYPE html>
<html lang="ru">
<head><meta charset="utf-8"><title>Rust ThreadPool Server</title>
<style>
  body{font-family:monospace;background:#0d1117;color:#c9d1d9;margin:0;padding:2rem}
  h1{color:#58a6ff}code{background:#161b22;padding:2px 6px;border-radius:4px;color:#79c0ff}
  a{color:#58a6ff}ul{line-height:2}
</style></head>
<body>
<h1>Rust Multithreaded Web Server</h1>
<p>Запущен с пулом потоков. Текущий поток обслуживает этот запрос.</p>
<ul>
  <li><a href="/">GET /</a> — эта страница</li>
  <li><a href="/slow">GET /slow</a> — задержка 3 сек (открой в двух вкладках!)</li>
  <li><a href="/info">GET /info</a> — информация о потоках</li>
</ul>
<p><code>ThreadPool</code> создан с 4 воркерами. Попробуй открыть <code>/slow</code>
в нескольких вкладках одновременно — сервер не заблокируется!</p>
</body></html>"#.to_string()
}

fn slow_page() -> String {
    r#"<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8"><title>Медленная страница</title>
<style>body{font-family:monospace;background:#0d1117;color:#c9d1d9;padding:2rem}h1{color:#f0883e}</style>
</head><body>
<h1>Медленный ответ (3 сек)</h1>
<p>Пока ты ждал, другие воркеры обрабатывали другие запросы.</p>
<p>Это и есть смысл ThreadPool: один медленный запрос не блокирует остальные.</p>
<a href="/" style="color:#58a6ff">← Назад</a>
</body></html>"#.to_string()
}

fn info_page() -> String {
    format!(r#"<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8"><title>Информация</title>
<style>body{{font-family:monospace;background:#0d1117;color:#c9d1d9;padding:2rem}}
h1{{color:#3fb950}}table{{border-collapse:collapse;width:100%}}
td,th{{border:1px solid #30363d;padding:8px 12px}}th{{background:#161b22}}</style>
</head><body>
<h1>Информация о сервере</h1>
<table>
  <tr><th>Параметр</th><th>Значение</th></tr>
  <tr><td>Размер пула</td><td>4 воркера</td></tr>
  <tr><td>Тип потоков</td><td>Системные (OS threads)</td></tr>
  <tr><td>Синхронизация</td><td>Arc&lt;Mutex&lt;Receiver&lt;Job&gt;&gt;&gt;</td></tr>
  <tr><td>Канал</td><td>std::sync::mpsc (многие → один)</td></tr>
  <tr><td>Shutdown</td><td>Graceful (Terminate + join)</td></tr>
</table>
<br><a href="/" style="color:#58a6ff">← Назад</a>
</body></html>"#)
}

fn not_found_page() -> String {
    r#"<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8"><title>404</title>
<style>body{font-family:monospace;background:#0d1117;color:#c9d1d9;padding:2rem}h1{color:#f85149}</style>
</head><body>
<h1>404 — Страница не найдена</h1>
<a href="/" style="color:#58a6ff">← На главную</a>
</body></html>"#.to_string()
}


fn main() {
    let addr = "127.0.0.1:7878";
    let listener = TcpListener::bind(addr).expect("Не удалось привязаться к адресу");
    let pool = ThreadPool::new(4);

    println!("Сервер запущен: http://{addr}");
    println!("   Остановить: Ctrl+C\n");

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                pool.execute(|| {
                    handle_connection(stream);
                });
            }
            Err(e) => {
                eprintln!("Ошибка соединения: {e}");
            }
        }
    }

    println!("Сервер завершает работу.");
}

