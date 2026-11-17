use std::fmt::Display;
use std::io::Write;
use std::str::FromStr;
use std::net::TcpListener;
use std::time::Duration;

fn main() {
    let settings = read_args();
    let listener = TcpListener::bind(("127.0.0.1", settings.port)).unwrap_or_else(|err| {
        eprintln!("featherdown: can't listen on 127.0.0.1:{} ({err})", settings.port);
        std::process::exit(1);
    });
    println!("featherdown: listening on http://127.0.0.1:{}", settings.port);

    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));

        let _ = stream.read_timeout();

        let body = "hello from featherdown\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContentType: text/plain\r\nContentLength: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
    }
}

struct Settings {
    postdir: String,
    url: String,
    title: String,
    threads: u16,
    port: u16,
    queue: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            postdir: String::from("./posts"),
            url: String::from("value"),
            title: String::from("My Site"),
            threads: 8,
            port: 8080,
            queue: 255
        }
    }    
}

fn read_args() -> Settings {
    let mut args = std::env::args().skip(1);
    let mut settings = Settings::default();
    const POST_DIR_FLAG: &str = "--posts";
    const URL_FLAG: &str = "--url";
    const TITLE_FLAG: &str = "--title";
    const THREADS_FLAG: &str = "--threads";
    const PORT_FLAG: &str = "--port";
    const QUEUE_FLAG: &str = "--queue";

    while let Some(arg) = args.next() {
        match arg.as_str() {
            POST_DIR_FLAG => settings.postdir = next_value(&mut args, POST_DIR_FLAG),
            URL_FLAG => settings.url = next_value(&mut args, URL_FLAG),
            TITLE_FLAG => settings.title = next_value(&mut args, TITLE_FLAG),
            THREADS_FLAG => settings.threads = parse_number_or_exit(THREADS_FLAG, next_value(&mut args, THREADS_FLAG), "1-65535"),
            PORT_FLAG => settings.port = parse_number_or_exit("--port", next_value(&mut args, PORT_FLAG), "1-65535"),
            QUEUE_FLAG => settings.queue = parse_number_or_exit("--queue", next_value(&mut args, QUEUE_FLAG),"1-255"),
            other => {
                eprintln!("unknown flag: {other}");
                std::process::exit(2);
            }
        }
    }
    settings
}

fn next_value(args: &mut impl Iterator<Item = String>, flag: &str) -> String {
    args.next().unwrap_or_else(|| {
        eprintln!("{flag}: missing value");
        std::process::exit(2);
    })
}

fn parse_number_or_exit<T>(flag: &str, raw: String, expected: &str) -> T 
where 
    T: FromStr,
    T::Err: Display {
    raw.parse().unwrap_or_else(|error| {
        eprintln!("{flag}: invalid value '{raw}' ({error}); expected {expected}");
        std::process::exit(2);
    })
}

#[cfg(test)]
mod tests {

}