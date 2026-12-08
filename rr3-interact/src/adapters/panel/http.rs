// SPDX-License-Identifier: Apache-2.0
//! 面板 HTTP 编解码面：**进程内唯一**读写 HTTP 字节的地方。
//!
//! 分层理由（解析 / 渲染两面自持）：路由（`server.rs`）只认
//! [`Rr3HttpRequest`](super::server::Rr3HttpRequest) 这个已解好的结构，执行面只认
//! 分派枚举——两者都不碰字节流。协议面是 HTTP/1.1 子集：请求行 + 头（只认
//! Content-Length）+ 定长 body；不做 keep-alive、不做 chunked、不做 TLS，
//! 一问一答 `Connection: close`。
//!
//! 全部读路径**边读边判上界**（`rr3_read_line_cap`）：慢速客户端不发 `\n` 也
//! 顶不穿面板线程内存——上界在读取过程中逐块判定，不做事后长度检查。
//!
//! 请求解析按三段拆开（请求行 / 头区 / body），每段独立可测：一段的判据坏了
//! 不会把另一段的错误文案淹没在同一函数里。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::server::{Rr3HttpRequest, Rr3PanelLimits};

/// 从缓冲读一行，**边读边判上界**：单行超 `cap` 立即 Err，不把整行读进内存。
///
/// `BufRead::read_line` 会一直分配到换行符为止——慢速客户端只要不发 `\n`，就能
/// 用一条超长请求行/头行把面板线程的内存顶穿（读超时只限时间，不限已分配量）。
/// 这里走 `fill_buf`/`consume`：每次只消费缓冲里的可见块，超界时 `out` 最多
/// `cap` 字节。返回追加字节数；0 = EOF。
pub(super) fn rr3_read_line_cap(
    reader: &mut impl BufRead,
    cap: usize,
    what: &str,
    out: &mut String,
) -> Result<usize, String> {
    let mut used = 0usize;
    loop {
        let buf = reader
            .fill_buf()
            .map_err(|e| format!("读{what}失败: {e}"))?;
        if buf.is_empty() {
            return Ok(used);
        }
        let (take, complete) = rr3_line_span(buf);
        if used + take > cap {
            return Err(format!("{what}超界（单行 > {cap}B）"));
        }
        let chunk = rr3_utf8(&buf[..take], what)?;
        out.push_str(chunk);
        reader.consume(take);
        used += take;
        if complete {
            return Ok(used);
        }
    }
}

/// 行切点：到换行的前缀长度 + 是否含换行（无换行 = 整块未完成）。
fn rr3_line_span(buf: &[u8]) -> (usize, bool) {
    match buf.iter().position(|&b| b == b'\n') {
        Some(i) => (i + 1, true),
        None => (buf.len(), false),
    }
}

/// 可见块转 UTF-8（错误文案带段名）。
fn rr3_utf8<'a>(bytes: &'a [u8], what: &str) -> Result<&'a str, String> {
    std::str::from_utf8(bytes).map_err(|e| format!("{what}不是合法 UTF-8: {e}"))
}

/// 从连接上读一个请求：请求行 → 头（找 Content-Length）→ 读满 body。
/// 半包/慢客户端按 [`Rr3PanelLimits::read_timeout`] 折 Err，不 panic 不占线程；
/// 头区/body 上界同取 [`Rr3PanelLimits`]（I-18②：限额经 shared 贯穿）。
pub fn rr3_http_read_req(
    stream: &TcpStream,
    limits: &Rr3PanelLimits,
) -> Result<Rr3HttpRequest, String> {
    let mut reader = rr3_req_reader(stream, limits.read_timeout)?;
    let (method, path, body) = rr3_req_parts(&mut reader, limits)?;
    Ok(Rr3HttpRequest { method, path, body })
}

/// 读侧连接包装：请求总时限 + 单次读耐心（批806）。`read_timeout` 的文档语义是
/// "请求读耐心"，旧实现只把它设成每次 `read` 的套接字超时——慢速客户端按字节
/// 滴灌时每个字节都落在耐心窗内，单请求可被拖过任意长，8 个槽位被长期占住即
/// 面板失联。本包装器在每次 `read` 前按剩余总预算重设超时：预算耗尽即
/// `TimedOut`，单次读仍不超过 `patience`（与旧行为同界）。
struct Rr3DeadlineConn {
    conn: TcpStream,
    deadline: Instant,
    patience: Duration,
}

impl Read for Rr3DeadlineConn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let now = Instant::now();
        if now >= self.deadline {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "请求总时限耗尽（半包/慢客户端）",
            ));
        }
        self.conn
            .set_read_timeout(Some((self.deadline - now).min(self.patience)))?;
        self.conn.read(buf)
    }
}

/// 读侧连接包装：克隆句柄进总时限读面 + `BufReader`（写侧仍用原连接）。
fn rr3_req_reader(
    stream: &TcpStream,
    read_timeout: Duration,
) -> Result<BufReader<Rr3DeadlineConn>, String> {
    let conn = stream
        .try_clone()
        .map_err(|e| format!("try_clone 失败: {e}"))?;
    Ok(BufReader::new(Rr3DeadlineConn {
        conn,
        deadline: Instant::now() + read_timeout,
        patience: read_timeout,
    }))
}

/// 请求行 → 头区 → body 三段读取：请求行与头区共用同一总额预算（请求行不设界
/// 的话，单行无 \n 的慢发可让读侧无界增长），body 上界先判、再分配。
fn rr3_req_parts(
    reader: &mut impl BufRead,
    limits: &Rr3PanelLimits,
) -> Result<(String, String, Vec<u8>), String> {
    let (method, path, content_length) = rr3_req_head(reader, limits)?;
    // body 上界先判、再分配：按声明长度 `vec![0; n]` 前必须确认 n 在限内
    rr3_body_cap(content_length, limits.body_limit)?;
    Ok((method, path, rr3_req_body(reader, content_length)?))
}

/// 请求行 + 头区（两段共用同一总额预算），返回（方法, 路径, 声明 body 长度）。
fn rr3_req_head(
    reader: &mut impl BufRead,
    limits: &Rr3PanelLimits,
) -> Result<(String, String, usize), String> {
    let (method, path, used) = rr3_req_line(reader, limits.header_limit)?;
    // 请求行与头区共用同一总额预算：请求行不设界的话，单行无 \n 的慢发可让读侧
    // 无界增长（局域网 DoS 面，静态审计 0.0.8b 收口）。
    let content_length = rr3_req_heads(reader, limits.header_limit, used)?;
    Ok((method, path, content_length))
}

/// body 声明长度上界（分配前判）。
fn rr3_body_cap(len: usize, limit: usize) -> Result<(), String> {
    if len > limit {
        return Err(format!("body 超界（>{limit}B）"));
    }
    Ok(())
}

/// 请求行："METHOD /path HTTP/1.x" →（方法, 路径, 已用头区字节数）。
fn rr3_req_line(reader: &mut impl BufRead, cap: usize) -> Result<(String, String, usize), String> {
    let mut line = String::new();
    let used = rr3_read_line_cap(reader, cap, "请求行", &mut line)?;
    if used == 0 {
        return Err("请求行不完整: 对端关闭".to_string());
    }
    let mut parts = line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| format!("请求行不完整: {line:?}"))?
        .to_string();
    let path = parts
        .next()
        .ok_or_else(|| format!("请求行缺路径: {line:?}"))?
        .to_string();
    Ok((method, path, used))
}

/// 读头区直到空行（或 EOF，与 `read_line` 的 0 字节语义一致）：只认
/// Content-Length，其余头一律忽略。返回声明的 body 长度。
fn rr3_req_heads(reader: &mut impl BufRead, cap: usize, mut used: usize) -> Result<usize, String> {
    let mut content_length = 0usize;
    while let Some((head, n)) = rr3_head_read(reader, cap, used)? {
        used += n;
        if !rr3_head_line(&head, &mut content_length)? {
            break;
        }
    }
    Ok(content_length)
}

/// 读一条头行：先判剩余预算，再按剩余额度读（返回 None = EOF）。
fn rr3_head_read(
    reader: &mut impl BufRead,
    cap: usize,
    used: usize,
) -> Result<Option<(String, usize)>, String> {
    let remaining = rr3_head_room(cap, used)?;
    let mut head = String::new();
    let n = rr3_read_line_cap(reader, remaining, "头区", &mut head)?;
    if n == 0 {
        return Ok(None);
    }
    Ok(Some((head, n)))
}

/// 头区剩余预算（0 = 超界）。
fn rr3_head_room(cap: usize, used: usize) -> Result<usize, String> {
    let remaining = cap.saturating_sub(used);
    if remaining == 0 {
        return Err(format!("头区超界（>{cap}B）"));
    }
    Ok(remaining)
}

/// 单条头行落位：空行 = 头区结束；只认 Content-Length。
fn rr3_head_line(head: &str, content_length: &mut usize) -> Result<bool, String> {
    let Some(v) = rr3_content_length(head)? else {
        return Ok(!head.trim_end().is_empty());
    };
    *content_length = v;
    Ok(true)
}

/// `Content-Length` 头取值：空行/不认的头行回 None，非数字点名。
fn rr3_content_length(head: &str) -> Result<Option<usize>, String> {
    let head = head.trim_end();
    if head.is_empty() {
        return Ok(None);
    }
    let lower = head.to_ascii_lowercase();
    let Some(v) = lower.strip_prefix("content-length:").map(str::trim) else {
        return Ok(None);
    };
    v.parse()
        .map(Some)
        .map_err(|_| format!("Content-Length 不是数字: {v:?}"))
}

/// 按声明长度读满 body——半包在这里等满或超时。
fn rr3_req_body(reader: &mut impl Read, len: usize) -> Result<Vec<u8>, String> {
    let mut body = vec![0u8; len];
    reader
        .read_exact(&mut body)
        .map_err(|e| format!("读 body 失败（半包/超时）: {e}"))?;
    Ok(body)
}

/// 连接写侧耐心（机制面，B16 审计）：读侧已由 [`rr3_http_read_req`] 设界，写侧
/// 同样必须有界——对端只连不读时 `write_all` 会一直堵在"发送缓冲已满"，连接
/// 线程与并发槽位一起被钉死（8 槽耗尽＝面板整体失联）。失败只回 Err 由调用方
/// 记一条，不上抛：耐心设不上也不该让连接连"回错误"的机会都没有。
pub fn rr3_http_patience(stream: &TcpStream, patience: Duration) -> Result<(), String> {
    stream
        .set_write_timeout(Some(patience))
        .map_err(|e| format!("设写超时失败: {e}"))
}

/// 写一个 HTTP 应答并关连接（Connection: close：一问一答，与 ctl 短连同口径）
pub fn rr3_http_respond(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(body))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("写应答失败: {e}"))
}

/// 请求体 JSON 解析：面板的 POST body 必须是 JSON 对象（空 body 视为 `{}`——
/// beep/reboot 这类无参动作允许裸 POST）
pub(super) fn rr3_panel_body_json(body: &[u8]) -> Result<Value, String> {
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(json!({}));
    }
    let text = std::str::from_utf8(body).map_err(|e| format!("body 非 UTF-8: {e}"))?;
    serde_json::from_str(text).map_err(|e| format!("body 不是合法 JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B-10（本轮审计）：超长且无换行的请求行/头行必须在读取过程中被上界截停，
    /// 不允许先把整行分配进内存再判长度（慢速客户端可借此顶穿面板线程内存）。
    #[test]
    fn read_line_cap_growth() {
        let mut c = std::io::Cursor::new(vec![b'a'; 4096]);
        let mut out = String::new();
        let e = rr3_read_line_cap(&mut c, 64, "请求行", &mut out).unwrap_err();
        assert!(e.contains("超界"), "{e}");
        assert!(out.len() <= 64, "已读内容不得超过上界: {}", out.len());
    }

    /// 正常行/EOF 语义：按行截断、返回追加字节数，EOF 返回 0
    #[test]
    fn read_cap_line_eof() {
        let mut c = std::io::Cursor::new(b"GET /x HTTP/1.1\r\nHost: a\r\n".to_vec());
        let mut out = String::new();
        assert_eq!(
            rr3_read_line_cap(&mut c, 64, "请求行", &mut out).unwrap(),
            17
        );
        assert_eq!(out, "GET /x HTTP/1.1\r\n");
        let mut out = String::new();
        assert_eq!(rr3_read_line_cap(&mut c, 64, "头区", &mut out).unwrap(), 9);
        assert_eq!(out, "Host: a\r\n");
        let mut out = String::new();
        assert_eq!(
            rr3_read_line_cap(&mut c, 64, "头区", &mut out).unwrap(),
            0,
            "EOF 必须返回 0"
        );
    }

    /// 写侧耐心（B16 审计）：对端只连不读时，应答写必须在耐心窗内放弃——不允许
    /// 把连接线程永久钉在"发送缓冲已满"的写调用上（8 槽位耗尽＝面板失联）。
    #[test]
    fn patience_peer_reads() {
        use std::net::TcpListener;
        use std::time::Instant;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let _peer = TcpStream::connect(addr).unwrap(); // 只建连、绝不读
        let (mut server, _) = listener.accept().unwrap();
        rr3_http_patience(&server, Duration::from_millis(100)).unwrap();
        let body = vec![7u8; 16 << 20]; // 远超本机收发缓冲合计，必然堵在写侧
        let started = Instant::now();
        let r = rr3_http_respond(&mut server, 200, "OK", "application/octet-stream", &body);
        assert!(r.is_err(), "对端不读必须回 Err，不可无限阻塞: {r:?}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "必须在耐心窗内放弃（实测 {:?}）",
            started.elapsed()
        );
    }

    /// 声明长度超界的 body 必须在**分配前**被拒（B44 审计）：面板对局域网开放，
    /// 若按 `Content-Length` 直接 `vec![0; n]`，一个 `999999999999` 的声明就是一次
    /// 必然 OOM/abort。本用例钉"先判上界、再分配"这条顺序。
    #[test]
    fn oversized_rej_alloc() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let mut peer = TcpStream::connect(addr).unwrap();
        let (server, _) = listener.accept().unwrap();
        peer.write_all(b"POST /api/x HTTP/1.1\r\nContent-Length: 999999999999\r\n\r\n")
            .unwrap();
        let limits = Rr3PanelLimits {
            body_limit: 1024,
            ..Rr3PanelLimits::default()
        };
        let e = rr3_http_read_req(&server, &limits).unwrap_err();
        assert!(e.contains("body 超界"), "超界须在分配前拒: {e}");
    }

    /// 请求总时限（批806）：逐读耐心永远满足的"滴灌"客户端不得把单请求拖过总
    /// 预算——deadline 置为构造时刻，首发读即 TimedOut（确定性锚，不睡表）。
    #[test]
    fn req_deadline_expired() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let _peer = TcpStream::connect(addr).unwrap();
        let (server, _) = listener.accept().unwrap();
        let mut c = Rr3DeadlineConn {
            conn: server,
            deadline: Instant::now(),
            patience: Duration::from_millis(50),
        };
        let e = c.read(&mut [0u8; 8]).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(e.to_string().contains("总时限"), "{e}");
    }

    /// 三段解析各自的坏形判据：缺路径、非法 Content-Length、头区超界
    #[test]
    fn req_rej_bad_shapes() {
        let mut c = std::io::Cursor::new(b"GET\r\n".to_vec());
        assert!(rr3_req_line(&mut c, 64).unwrap_err().contains("缺路径"));

        let mut c = std::io::Cursor::new(b"Content-Length: x\r\n\r\n".to_vec());
        assert!(rr3_req_heads(&mut c, 64, 0)
            .unwrap_err()
            .contains("不是数字"));

        let mut c = std::io::Cursor::new(b"Host: a\r\n\r\n".to_vec());
        assert!(rr3_req_heads(&mut c, 4, 0)
            .unwrap_err()
            .contains("头区超界"));
    }
}
