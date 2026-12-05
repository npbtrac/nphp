#!/usr/bin/env python3
"""Sends sustained mixed load to WordPress or the Laravel test app and
checks that no request fails and that the server's memory stays flat.

    python3 -I tools/soak_test.py --app wordpress --wp-url URL \\
        --wp-password-file FILE --duration 1800 --memory-pid PID \\
        --result-file soak.json

reference/ref.sh soak php|nphp|nphp-serve runs it against php-fpm, nphp
fpm (both behind nginx) and nphp serve. `--concurrency` clients (8 by
default) each loop for `--duration` seconds over a weighted mix of
requests:

- WordPress: the front page, a post, search, the REST API, the RSS feed,
  admin pages as a logged-in administrator (each client its own user:
  WordPress keeps a user's sessions in one meta value), comments posted
  by that user, wp-cron.php and a login now and then;
- Laravel: the welcome page, routes with parameters, Blade, a database
  listing, sessions (a value written then read back), CSRF (a form
  posted with its token), registration, logout and login, and uploads
  read back byte for byte.

Every answer is checked: its status must be the expected one (2xx or 3xx,
or the 404 of a missing page) and its body must hold what the page shows;
anything else, and any network error or timeout, is an error.

Every `--sample-interval` seconds the resident memory (VmRSS) of each
`--memory-pid` process and all its descendants (php-fpm's master and
children) is sampled. Pass criteria, written in the result file:

- no error;
- no memory growth, for each sampled process: the samples after the
  warm-up (the first quarter of the run, at least 60 seconds) are split
  in two halves; the second half's least-squares slope, times the second
  half's length, must stay under GROWTH_LIMIT_SHARE of the median RSS (or
  GROWTH_LIMIT_FLOOR_KB, whichever is larger), and the second half's
  highest sample must not exceed the first half's highest by more than
  the same amount.

The result file has the request count, every error (up to 500 in
detail), the latency percentiles overall and per page, and the memory
samples. With `--speed-requests N`, each main page of the app is first
timed N times, one request at a time (the median and p95 go in the result
file's `speed`); `--duration 0` then skips the load (reference/ref.sh
speed). Only the Python standard library is used.
"""

import argparse
import hashlib
import json
import os
import random
import sys
import threading
import time
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from concurrency_check import HttpClient, find_csrf_token, log_in_wordpress  # noqa: E402

GROWTH_LIMIT_SHARE = 0.05
GROWTH_LIMIT_FLOOR_KB = 16 * 1024
ERROR_DETAIL_LIMIT = 500
SEARCH_WORD_ITEMS = ("hello", "world", "soak", "nphp", "sample", "page", "missing")


class SoakError(Exception):
    """An answer that isn't what the page should answer."""


class SoakRecorder:
    """The requests, errors and latencies of every client, behind a lock."""

    def __init__(self):
        self.record_lock = threading.Lock()
        self.request_count = 0
        self.error_count = 0
        self.error_items = []
        self.latency_map = {}

    def record_request(self, action_name, elapsed_seconds):
        with self.record_lock:
            self.request_count += 1
            self.latency_map.setdefault(action_name, []).append(elapsed_seconds)

    def record_error(self, action_name, error_text):
        with self.record_lock:
            self.error_count += 1
            if len(self.error_items) < ERROR_DETAIL_LIMIT:
                self.error_items.append({"time": round(time.time(), 3), "action": action_name, "error": error_text})
            print(f"ERROR {action_name}: {error_text}", flush=True)


class TimedClient:
    """An HttpClient whose every request is timed, recorded and checked."""

    def __init__(self, soak_recorder, action_name):
        self.http_client = HttpClient()
        self.soak_recorder = soak_recorder
        self.action_name = action_name

    def send_checked(self, request_url, expected_status=200, body_marker=None, **request_options):
        start_time = time.monotonic()
        try:
            response_status, header_map, body_bytes = self.http_client.send_request(request_url, **request_options)
        finally:
            self.soak_recorder.record_request(self.action_name, time.monotonic() - start_time)
        if response_status != expected_status:
            raise SoakError(f"{request_url} answered {response_status}, not {expected_status}: {body_bytes[:160]!r}")
        if body_marker is not None and body_marker not in body_bytes:
            raise SoakError(f"{request_url} answered {response_status} without {body_marker!r}")
        return header_map, body_bytes

    def post_checked(self, request_url, field_map, expected_status=302, body_marker=None):
        return self.send_checked(request_url, expected_status, body_marker,
                                 body_bytes=urllib.parse.urlencode(field_map).encode(),
                                 header_map={"Content-Type": "application/x-www-form-urlencoded"})


# ---- WordPress ----

def create_wordpress_users(argument_map):
    """One administrator per client (their logins don't log each other
    out), and a few posts to read; returns the accounts and the posts (id, link)."""
    admin_client, failure_text = log_in_wordpress(argument_map.wp_url, argument_map.wp_user,
                                                  argument_map.wp_password)
    if admin_client is None:
        raise SoakError(f"the admin can't log in: {failure_text}")
    _, _, nonce_bytes = admin_client.send_request(f"{argument_map.wp_url}/wp-admin/admin-ajax.php?action=rest-nonce")
    header_map = {"X-WP-Nonce": nonce_bytes.decode().strip(), "Content-Type": "application/json"}
    run_token = os.urandom(4).hex()
    account_items = []
    for client_index in range(argument_map.concurrency):
        user_name = f"soak-{run_token}-{client_index}"
        password_text = "Soak-" + os.urandom(8).hex()
        create_status, _, create_body = admin_client.send_request(
            f"{argument_map.wp_url}/?rest_route=/wp/v2/users",
            json.dumps({"username": user_name, "password": password_text, "email": f"{user_name}@example.com",
                        "roles": ["administrator"]}).encode(), header_map, "POST")
        if create_status != 201:
            raise SoakError(f"creating a user answered {create_status}: {create_body[:160]!r}")
        account_items.append((user_name, password_text))
    post_link_items = []
    for post_index in range(8):
        paragraph_text = " ".join(random.choice(SEARCH_WORD_ITEMS) for _ in range(120))
        create_status, _, create_body = admin_client.send_request(
            f"{argument_map.wp_url}/?rest_route=/wp/v2/posts",
            json.dumps({"title": f"Soak post {post_index}", "status": "publish",
                        "content": f"<!-- wp:paragraph --><p>{paragraph_text}</p><!-- /wp:paragraph -->"}).encode(),
            header_map, "POST")
        if create_status != 201:
            raise SoakError(f"creating a post answered {create_status}: {create_body[:160]!r}")
        post_item = json.loads(create_body)
        post_link_items.append((post_item["id"], post_item["link"]))
    return account_items, post_link_items


def run_wp_front(context_map):
    context_map["visitor"].send_checked(f"{context_map['url']}/", body_marker=b"</html>")


def run_wp_post(context_map):
    _, post_link = random.choice(context_map["post_items"])
    context_map["visitor"].send_checked(post_link, body_marker=b"Soak post")


def run_wp_search(context_map):
    search_word = random.choice(SEARCH_WORD_ITEMS)
    context_map["visitor"].send_checked(f"{context_map['url']}/?s={search_word}", body_marker=b"</html>")


def run_wp_rest(context_map):
    _, body_bytes = context_map["visitor"].send_checked(f"{context_map['url']}/?rest_route=/wp/v2/posts")
    if not isinstance(json.loads(body_bytes), list):
        raise SoakError("the REST posts answer isn't a list")


def run_wp_feed(context_map):
    context_map["visitor"].send_checked(f"{context_map['url']}/?feed=rss2", body_marker=b"<rss")


def run_wp_admin(context_map):
    admin_path, page_marker = random.choice((
        ("/wp-admin/", b"Dashboard"),
        ("/wp-admin/edit.php", b"Posts"),
        ("/wp-admin/edit-comments.php", b"Comments"),
        ("/wp-admin/options-general.php", b"General Settings"),
        ("/wp-admin/plugins.php", b"Plugins"),
        ("/wp-admin/upload.php", b"Media Library"),
        ("/wp-admin/post-new.php", b"wp-block-editor"),
    ))
    context_map["editor"].send_checked(f"{context_map['url']}{admin_path}", body_marker=page_marker)


def run_wp_comment(context_map):
    post_id, _ = random.choice(context_map["post_items"])
    context_map["editor"].post_checked(f"{context_map['url']}/wp-comments-post.php", {
        "comment_post_ID": str(post_id), "comment": "Soak comment " + os.urandom(8).hex(), "comment_parent": "0",
    })


def run_wp_cron(context_map):
    context_map["visitor"].send_checked(f"{context_map['url']}/wp-cron.php?doing_wp_cron={time.time():.6f}")


def run_wp_login(context_map):
    user_name, password_text = context_map["account"]
    editor_client = context_map["editor"]
    editor_client.send_checked(f"{context_map['url']}/wp-login.php")
    editor_client.post_checked(f"{context_map['url']}/wp-login.php",
                               {"log": user_name, "pwd": password_text, "testcookie": "1"})


WORDPRESS_ACTION_ITEMS = (
    ("wp-front", run_wp_front, 6),
    ("wp-post", run_wp_post, 4),
    ("wp-search", run_wp_search, 2),
    ("wp-rest", run_wp_rest, 2),
    ("wp-feed", run_wp_feed, 1),
    ("wp-admin", run_wp_admin, 3),
    ("wp-comment", run_wp_comment, 1),
    ("wp-cron", run_wp_cron, 1),
    ("wp-login", run_wp_login, 0.5),
)


def prepare_wordpress_context(argument_map, soak_recorder, client_index, shared_map):
    account_item = shared_map["accounts"][client_index]
    context_map = {"url": argument_map.wp_url, "post_items": shared_map["post_items"], "account": account_item}
    context_map["visitor"] = TimedClient(soak_recorder, "wp-visitor")
    context_map["editor"] = TimedClient(soak_recorder, "wp-login")
    run_wp_login(context_map)
    return context_map


# ---- Laravel ----

def run_lv_welcome(context_map):
    context_map["client"].send_checked(f"{context_map['url']}/", body_marker=b"Laravel")


def run_lv_route(context_map):
    route_path, page_marker = random.choice((
        ("/hello/World", b"Hello, World"),
        ("/greet", b"Hi, guest"),
        ("/greet/Soak", b"Hi, Soak"),
    ))
    context_map["client"].send_checked(f"{context_map['url']}{route_path}", body_marker=page_marker)


def run_lv_blade(context_map):
    context_map["client"].send_checked(f"{context_map['url']}/blade", body_marker=b"&lt;script&gt;")


def run_lv_posts(context_map):
    context_map["client"].send_checked(f"{context_map['url']}/posts")


def run_lv_session(context_map):
    session_value = os.urandom(6).hex()
    context_map["client"].send_checked(f"{context_map['url']}/session/put/{session_value}", body_marker=b"stored")
    _, body_bytes = context_map["client"].send_checked(f"{context_map['url']}/session/get")
    if body_bytes.strip() != session_value.encode():
        raise SoakError(f"the session gave {body_bytes[:60]!r}, not {session_value}")


def run_lv_csrf(context_map):
    _, page_bytes = context_map["client"].send_checked(f"{context_map['url']}/csrf")
    context_map["client"].post_checked(f"{context_map['url']}/csrf", {"_token": find_csrf_token(page_bytes)},
                                       expected_status=200, body_marker=b"csrf ok")


def run_lv_missing(context_map):
    context_map["client"].send_checked(f"{context_map['url']}/soak-missing-page", expected_status=404)


def run_lv_account(context_map):
    base_url = context_map["url"]
    account_client = TimedClient(context_map["recorder"], "lv-account")
    _, page_bytes = account_client.send_checked(f"{base_url}/register")
    password_text = "Soak-" + os.urandom(6).hex()
    email_text = f"soak-{os.urandom(6).hex()}@example.com"
    account_client.post_checked(f"{base_url}/register", {
        "_token": find_csrf_token(page_bytes), "name": "Soak Client", "email": email_text,
        "password": password_text, "password_confirmation": password_text,
    })
    _, page_bytes = account_client.send_checked(f"{base_url}/dashboard", body_marker=b"Logged in as Soak Client")
    account_client.post_checked(f"{base_url}/logout", {"_token": find_csrf_token(page_bytes)})
    _, page_bytes = account_client.send_checked(f"{base_url}/login")
    account_client.post_checked(f"{base_url}/login", {
        "_token": find_csrf_token(page_bytes), "email": email_text, "password": password_text,
    })
    account_client.send_checked(f"{base_url}/dashboard", body_marker=b"Logged in as Soak Client")


def run_lv_upload(context_map):
    upload_client = context_map["client"]
    _, page_bytes = upload_client.send_checked(f"{context_map['url']}/csrf")
    # Text, so fileinfo always answers text/plain and Laravel stores it as
    # .txt: random bytes match one of libmagic's patterns now and then
    # (an Amiga font, once in 3,500 uploads, on php as on nphp), whose type
    # has no extension, and the download route wants one.
    file_bytes = os.urandom(32 * 1024).hex().encode()
    start_time = time.monotonic()
    upload_status, _, upload_body = upload_client.http_client.post_multipart(
        f"{context_map['url']}/upload", {"_token": find_csrf_token(page_bytes)}, "file", "soak.txt", file_bytes,
        {"Accept": "application/json"})
    context_map["recorder"].record_request("lv-upload", time.monotonic() - start_time)
    if upload_status != 200:
        raise SoakError(f"the upload answered {upload_status}: {upload_body[:160]!r}")
    upload_item = json.loads(upload_body)
    if upload_item.get("sha1") != hashlib.sha1(file_bytes).hexdigest():
        raise SoakError("the stored file's sha1 differs")
    _, stored_bytes = upload_client.send_checked(f"{context_map['url']}/uploads/{upload_item.get('name')}")
    if stored_bytes != file_bytes:
        raise SoakError("the downloaded file differs")


LARAVEL_ACTION_ITEMS = (
    ("lv-welcome", run_lv_welcome, 5),
    ("lv-route", run_lv_route, 3),
    ("lv-blade", run_lv_blade, 2),
    ("lv-posts", run_lv_posts, 2),
    ("lv-session", run_lv_session, 3),
    ("lv-csrf", run_lv_csrf, 2),
    ("lv-missing", run_lv_missing, 1),
    ("lv-account", run_lv_account, 1),
    ("lv-upload", run_lv_upload, 1),
)


def prepare_laravel_context(argument_map, soak_recorder, _client_index, _shared_map):
    return {"url": argument_map.laravel_url, "recorder": soak_recorder,
            "client": TimedClient(soak_recorder, "lv-client")}


# ---- speed: the main pages, one request at a time ----

def list_wordpress_speed_pages(argument_map, shared_map):
    """(label, client, url) of WordPress's main pages; the admin pages as
    a logged-in administrator."""
    soak_recorder = SoakRecorder()
    context_map = prepare_wordpress_context(argument_map, soak_recorder, 0, shared_map)
    base_url = argument_map.wp_url
    visitor_client, editor_client = context_map["visitor"], context_map["editor"]
    return [
        ("front page", visitor_client, f"{base_url}/"),
        ("post", visitor_client, shared_map["post_items"][0][1]),
        ("search", visitor_client, f"{base_url}/?s=hello"),
        ("REST posts", visitor_client, f"{base_url}/?rest_route=/wp/v2/posts"),
        ("RSS feed", visitor_client, f"{base_url}/?feed=rss2"),
        ("wp-login.php", TimedClient(soak_recorder, "speed"), f"{base_url}/wp-login.php"),
        ("admin dashboard", editor_client, f"{base_url}/wp-admin/"),
        ("admin posts list", editor_client, f"{base_url}/wp-admin/edit.php"),
        ("block editor", editor_client, f"{base_url}/wp-admin/post-new.php"),
    ]


def list_laravel_speed_pages(argument_map, _shared_map):
    soak_recorder = SoakRecorder()
    base_url = argument_map.laravel_url
    visitor_client = TimedClient(soak_recorder, "speed")
    account_client = TimedClient(soak_recorder, "speed")
    _, page_bytes = account_client.send_checked(f"{base_url}/register")
    password_text = "Speed-" + os.urandom(6).hex()
    account_client.post_checked(f"{base_url}/register", {
        "_token": find_csrf_token(page_bytes), "name": "Speed Client",
        "email": f"speed-{os.urandom(6).hex()}@example.com",
        "password": password_text, "password_confirmation": password_text,
    })
    return [
        ("welcome", visitor_client, f"{base_url}/"),
        ("route with a parameter", visitor_client, f"{base_url}/hello/World"),
        ("Blade view", visitor_client, f"{base_url}/blade"),
        ("posts (database)", visitor_client, f"{base_url}/posts"),
        ("session read", visitor_client, f"{base_url}/session/get"),
        ("login form", TimedClient(soak_recorder, "speed"), f"{base_url}/login"),
        ("dashboard (logged in)", account_client, f"{base_url}/dashboard"),
    ]


def measure_page_speed(argument_map, shared_map):
    """Each main page `--speed-requests` times, one request at a time
    after 5 unmeasured ones: {label: latency summary}."""
    if argument_map.app == "wordpress":
        page_items = list_wordpress_speed_pages(argument_map, shared_map)
    else:
        page_items = list_laravel_speed_pages(argument_map, shared_map)
    speed_map = {}
    for page_label, page_client, page_url in page_items:
        for _ in range(5):
            page_client.send_checked(page_url)
        latency_items = []
        for _ in range(argument_map.speed_requests):
            start_time = time.monotonic()
            page_client.send_checked(page_url)
            latency_items.append(time.monotonic() - start_time)
        speed_map[page_label] = summarize_latency(latency_items)
        print(f"speed {page_label}: p50 {speed_map[page_label]['p50_ms']} ms, "
              f"p95 {speed_map[page_label]['p95_ms']} ms", flush=True)
    return speed_map


# ---- the run ----

def run_client_loop(argument_map, soak_recorder, client_index, shared_map, stop_event):
    action_items, prepare_context = APP_MAP[argument_map.app]
    random_source = random.Random(argument_map.seed * 1000 + client_index)
    weight_items = [action_weight for _, _, action_weight in action_items]
    try:
        context_map = prepare_context(argument_map, soak_recorder, client_index, shared_map)
    except Exception as setup_error:  # noqa: BLE001 - recorded as an error
        soak_recorder.record_error("setup", repr(setup_error))
        return
    while not stop_event.is_set():
        action_name, action_function, _ = random_source.choices(action_items, weight_items)[0]
        for client_item in context_map.values():
            if isinstance(client_item, TimedClient):
                client_item.action_name = action_name
        try:
            action_function(context_map)
        except Exception as action_error:  # noqa: BLE001 - recorded as an error
            soak_recorder.record_error(action_name, f"{type(action_error).__name__}: {action_error}")


APP_MAP = {
    "wordpress": (WORDPRESS_ACTION_ITEMS, prepare_wordpress_context),
    "laravel": (LARAVEL_ACTION_ITEMS, prepare_laravel_context),
}


def list_process_tree(root_pid):
    """The process and all its descendants (from /proc/*/stat)."""
    parent_map = {}
    for entry_name in os.listdir("/proc"):
        if not entry_name.isdigit():
            continue
        try:
            with open(f"/proc/{entry_name}/stat", encoding="utf-8", errors="replace") as stat_file:
                stat_text = stat_file.read()
        except OSError:
            continue
        parent_pid = int(stat_text[stat_text.rfind(")") + 2:].split()[1])
        parent_map.setdefault(parent_pid, []).append(int(entry_name))
    pid_items = [root_pid]
    for pid_item in pid_items:
        pid_items.extend(parent_map.get(pid_item, []))
    return pid_items


def read_tree_rss_kb(root_pid):
    """The summed VmRSS (KiB) of a process tree, or None when it's gone."""
    total_kb = 0
    found_any = False
    for pid_item in list_process_tree(root_pid):
        try:
            with open(f"/proc/{pid_item}/status", encoding="utf-8") as status_file:
                for status_line in status_file:
                    if status_line.startswith("VmRSS:"):
                        total_kb += int(status_line.split()[1])
                        found_any = True
                        break
        except OSError:
            continue
    return total_kb if found_any else None


def compute_slope(point_items):
    """The least-squares slope of (x, y) points."""
    point_count = len(point_items)
    if point_count < 2:
        return 0.0
    mean_x = sum(point_x for point_x, _ in point_items) / point_count
    mean_y = sum(point_y for _, point_y in point_items) / point_count
    covariance_sum = sum((point_x - mean_x) * (point_y - mean_y) for point_x, point_y in point_items)
    variance_sum = sum((point_x - mean_x) ** 2 for point_x, _ in point_items)
    return covariance_sum / variance_sum if variance_sum else 0.0


def judge_memory_series(sample_items, warmup_seconds):
    """The verdict on one process's samples [(seconds, kb)]."""
    steady_items = [sample_item for sample_item in sample_items if sample_item[0] >= warmup_seconds]
    if len(steady_items) < 4:
        return {"passed": False, "reason": "too few samples after the warm-up"}
    half_index = len(steady_items) // 2
    first_half_items, second_half_items = steady_items[:half_index], steady_items[half_index:]
    sorted_kb_items = sorted(kb_value for _, kb_value in steady_items)
    median_kb = sorted_kb_items[len(sorted_kb_items) // 2]
    limit_kb = max(median_kb * GROWTH_LIMIT_SHARE, GROWTH_LIMIT_FLOOR_KB)
    slope_kb_per_second = compute_slope(second_half_items)
    second_half_span = second_half_items[-1][0] - second_half_items[0][0]
    projected_growth_kb = slope_kb_per_second * second_half_span
    first_peak_kb = max(kb_value for _, kb_value in first_half_items)
    second_peak_kb = max(kb_value for _, kb_value in second_half_items)
    verdict_map = {
        "start_kb": sample_items[0][1],
        "after_warmup_kb": steady_items[0][1],
        "end_kb": sample_items[-1][1],
        "median_kb": median_kb,
        "first_half_peak_kb": first_peak_kb,
        "second_half_peak_kb": second_peak_kb,
        "second_half_slope_kb_per_hour": round(slope_kb_per_second * 3600, 1),
        "projected_growth_kb": round(projected_growth_kb, 1),
        "limit_kb": round(limit_kb, 1),
        "passed": projected_growth_kb < limit_kb and second_peak_kb - first_peak_kb < limit_kb,
    }
    if not verdict_map["passed"]:
        verdict_map["reason"] = "the memory grows after the warm-up"
    return verdict_map


def find_percentile(sorted_items, percentile_share):
    if not sorted_items:
        return 0.0
    return sorted_items[min(len(sorted_items) - 1, int(len(sorted_items) * percentile_share))]


def summarize_latency(latency_items):
    sorted_items = sorted(latency_items)
    return {
        "count": len(sorted_items),
        "p50_ms": round(find_percentile(sorted_items, 0.50) * 1000, 1),
        "p95_ms": round(find_percentile(sorted_items, 0.95) * 1000, 1),
        "p99_ms": round(find_percentile(sorted_items, 0.99) * 1000, 1),
        "max_ms": round((sorted_items[-1] if sorted_items else 0.0) * 1000, 1),
    }


def parse_argument_map():
    argument_parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    argument_parser.add_argument("--app", choices=sorted(APP_MAP), required=True)
    argument_parser.add_argument("--wp-url")
    argument_parser.add_argument("--wp-user", default="admin")
    argument_parser.add_argument("--wp-password-file")
    argument_parser.add_argument("--laravel-url")
    argument_parser.add_argument("--concurrency", type=int, default=8)
    argument_parser.add_argument("--duration", type=float, default=300, help="seconds of load")
    argument_parser.add_argument("--warmup", type=float, help="seconds left out of the memory verdict")
    argument_parser.add_argument("--sample-interval", type=float, default=5)
    argument_parser.add_argument("--memory-pid", type=int, action="append", default=[],
                                 help="a process (with its descendants) whose memory is sampled; repeatable")
    argument_parser.add_argument("--speed-requests", type=int, default=0,
                                 help="first time each main page this many times, one request at a time")
    argument_parser.add_argument("--seed", type=int, default=20261206)
    argument_parser.add_argument("--result-file", required=True)
    argument_map = argument_parser.parse_args()
    argument_map.wp_password = ""
    if argument_map.wp_password_file:
        with open(argument_map.wp_password_file, encoding="utf-8") as password_file:
            argument_map.wp_password = password_file.read().strip()
    if argument_map.warmup is None:
        argument_map.warmup = max(60.0, argument_map.duration / 4)
    url_name = "wp_url" if argument_map.app == "wordpress" else "laravel_url"
    if not getattr(argument_map, url_name):
        argument_parser.error(f"--app {argument_map.app} needs --{url_name.replace('_', '-')}")
    return argument_map


def main():
    argument_map = parse_argument_map()
    random.seed(argument_map.seed)
    soak_recorder = SoakRecorder()
    shared_map = {}
    if argument_map.app == "wordpress":
        shared_map["accounts"], shared_map["post_items"] = create_wordpress_users(argument_map)
    speed_map = measure_page_speed(argument_map, shared_map) if argument_map.speed_requests > 0 else {}
    if argument_map.duration <= 0:
        with open(argument_map.result_file, "w", encoding="utf-8") as result_file:
            json.dump({"app": argument_map.app, "speed": speed_map}, result_file, indent=1)
            result_file.write("\n")
        return 0
    stop_event = threading.Event()
    thread_items = [threading.Thread(target=run_client_loop,
                                     args=(argument_map, soak_recorder, client_index, shared_map, stop_event))
                    for client_index in range(argument_map.concurrency)]
    start_time = time.monotonic()
    sample_map = {memory_pid: [] for memory_pid in argument_map.memory_pid}
    for client_thread in thread_items:
        client_thread.start()
    next_report = start_time + 60
    while True:
        elapsed_seconds = time.monotonic() - start_time
        for memory_pid, sample_items in sample_map.items():
            rss_kb = read_tree_rss_kb(memory_pid)
            if rss_kb is None:
                soak_recorder.record_error("memory", f"process {memory_pid} is gone")
            else:
                sample_items.append((round(elapsed_seconds, 1), rss_kb))
        if time.monotonic() >= next_report:
            memory_text = " ".join(f"{memory_pid}:{sample_items[-1][1] // 1024}MB"
                                   for memory_pid, sample_items in sample_map.items() if sample_items)
            print(f"{elapsed_seconds:7.0f} s: {soak_recorder.request_count} requests, "
                  f"{soak_recorder.error_count} errors, RSS {memory_text}", flush=True)
            next_report += 60
        if elapsed_seconds >= argument_map.duration:
            break
        time.sleep(min(argument_map.sample_interval, max(0.0, argument_map.duration - elapsed_seconds)))
    stop_event.set()
    for client_thread in thread_items:
        client_thread.join()
    run_seconds = time.monotonic() - start_time
    all_latency_items = [latency_item for latency_items in soak_recorder.latency_map.values()
                         for latency_item in latency_items]
    memory_verdict_map = {str(memory_pid): judge_memory_series(sample_items, argument_map.warmup)
                          for memory_pid, sample_items in sample_map.items()}
    is_passed = soak_recorder.error_count == 0 and all(
        verdict_item["passed"] for verdict_item in memory_verdict_map.values())
    result_map = {
        "app": argument_map.app,
        "concurrency": argument_map.concurrency,
        "duration_seconds": round(run_seconds, 1),
        "warmup_seconds": argument_map.warmup,
        "requests": soak_recorder.request_count,
        "requests_per_second": round(soak_recorder.request_count / run_seconds, 2),
        "error_count": soak_recorder.error_count,
        "error_items": soak_recorder.error_items,
        "latency": summarize_latency(all_latency_items),
        "latency_by_action": {action_name: summarize_latency(latency_items)
                              for action_name, latency_items in sorted(soak_recorder.latency_map.items())},
        "memory_verdict": memory_verdict_map,
        "memory_samples": {str(memory_pid): sample_items for memory_pid, sample_items in sample_map.items()},
        "speed": speed_map,
        "passed": is_passed,
    }
    with open(argument_map.result_file, "w", encoding="utf-8") as result_file:
        json.dump(result_map, result_file, indent=1)
        result_file.write("\n")
    overall_latency = result_map["latency"]
    print(f"{'PASS' if is_passed else 'FAIL'} {argument_map.app}: {soak_recorder.request_count} requests in "
          f"{run_seconds:.0f} s ({result_map['requests_per_second']}/s), {soak_recorder.error_count} errors, "
          f"latency p50 {overall_latency['p50_ms']} ms p95 {overall_latency['p95_ms']} ms "
          f"p99 {overall_latency['p99_ms']} ms")
    for memory_pid, verdict_item in memory_verdict_map.items():
        if "start_kb" not in verdict_item:
            print(f"    memory of {memory_pid}: {verdict_item['reason']}")
            continue
        print(f"    memory of {memory_pid}: {'flat' if verdict_item['passed'] else 'GROWS'}: start "
              f"{verdict_item['start_kb'] // 1024} MB, after warm-up {verdict_item['after_warmup_kb'] // 1024} MB, "
              f"end {verdict_item['end_kb'] // 1024} MB, second-half slope "
              f"{verdict_item['second_half_slope_kb_per_hour'] / 1024:.1f} MB/h (limit "
              f"{verdict_item['limit_kb'] / 1024:.0f} MB over the half)")
    return 0 if is_passed else 1


if __name__ == "__main__":
    sys.exit(main())
