#!/usr/bin/env python3
"""Sends parallel logins, uploads and same-session requests to WordPress
and the Laravel test app, and checks that none is lost or mixed up.

    python3 -I tools/concurrency_check.py --wp-url URL --wp-user USER \\
        --wp-password-file FILE --laravel-url URL --result-file FILE.json

reference/ref.sh concurrency runs it against php-fpm, nphp fpm (both
behind nginx) and nphp serve, and compares the results. Every check sends
`--parallel` requests (8 by default) at once, each from its own client:

- wp-login: each client logs in to WordPress as a user of its own (made
  first by the admin) and opens the dashboard.
- wp-upload: the admin uploads a different PNG from each client through
  the REST API; every one is stored once and reads back byte for byte.
- php-session: one PHP session (the files handler) is changed by every
  client at once; its file lock makes them run one at a time, so the
  counter ends at the number of clients and no write is lost.
- laravel-register: each client registers a user and opens the dashboard
  (Laravel's database sessions on SQLite).
- laravel-upload: each client uploads a different 1 MB file; every one is
  stored and reads back byte for byte.

The result file lists each check's outcome (`passed`, how many of the
clients succeeded) without times, so two engines' files compare equal
when they behave the same. Only the Python standard library is used.
"""

import argparse
import hashlib
import http.cookiejar
import json
import os
import re
import struct
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import zlib

REQUEST_TIMEOUT = 120


class NoRedirectHandler(urllib.request.HTTPRedirectHandler):
    """Hands redirects back as answers: the checks look at them."""

    def redirect_request(self, request_item, response_file, status_code, status_text, header_map, new_url):
        return None


class HttpClient:
    """One browser: its own cookies, no automatic redirects."""

    def __init__(self):
        self.cookie_jar = http.cookiejar.CookieJar()
        self.url_opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(self.cookie_jar), NoRedirectHandler())

    def send_request(self, request_url, body_bytes=None, header_map=None, method_name=None):
        """The status, headers and body of one request."""
        request_item = urllib.request.Request(request_url, data=body_bytes, headers=header_map or {},
                                              method=method_name)
        try:
            with self.url_opener.open(request_item, timeout=REQUEST_TIMEOUT) as response_file:
                return response_file.status, dict(response_file.headers), response_file.read()
        except urllib.error.HTTPError as http_error:
            return http_error.code, dict(http_error.headers), http_error.read()

    def post_form(self, request_url, field_map):
        return self.send_request(request_url, urllib.parse.urlencode(field_map).encode(),
                                 {"Content-Type": "application/x-www-form-urlencoded"})

    def post_multipart(self, request_url, field_map, file_field, file_name, file_bytes, extra_header_map=None):
        boundary_text = "nphpconcurrency" + hashlib.sha1(file_bytes).hexdigest()[:16]
        body_parts = []
        for field_name, field_value in field_map.items():
            body_parts.append(f"--{boundary_text}\r\nContent-Disposition: form-data; name=\"{field_name}\"\r\n\r\n"
                              f"{field_value}\r\n".encode())
        body_parts.append(f"--{boundary_text}\r\nContent-Disposition: form-data; name=\"{file_field}\"; "
                          f"filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n".encode())
        body_parts.append(file_bytes)
        body_parts.append(f"\r\n--{boundary_text}--\r\n".encode())
        header_map = {"Content-Type": f"multipart/form-data; boundary={boundary_text}"}
        header_map.update(extra_header_map or {})
        return self.send_request(request_url, b"".join(body_parts), header_map)


def run_parallel(client_count, client_action):
    """Runs `client_action(client_index)` in `client_count` threads that
    start together; returns their results (an exception becomes its text)."""
    result_items = [None] * client_count
    start_barrier = threading.Barrier(client_count)

    def run_client(client_index):
        start_barrier.wait()
        try:
            result_items[client_index] = client_action(client_index)
        except Exception as action_error:  # noqa: BLE001 - reported, not raised
            result_items[client_index] = f"error: {action_error!r}"

    thread_items = [threading.Thread(target=run_client, args=(client_index,)) for client_index in range(client_count)]
    for client_thread in thread_items:
        client_thread.start()
    for client_thread in thread_items:
        client_thread.join()
    return result_items


def make_png_bytes(image_seed):
    """A small, valid PNG that differs for each seed (8x8, RGB)."""
    pixel_rows = b"".join(b"\0" + bytes((image_seed * 37 + row_index * 8 + column_index) % 256
                                        for column_index in range(24)) for row_index in range(8))

    def make_chunk(chunk_type, chunk_data):
        return (struct.pack(">I", len(chunk_data)) + chunk_type + chunk_data
                + struct.pack(">I", zlib.crc32(chunk_type + chunk_data) & 0xFFFFFFFF))

    return (b"\x89PNG\r\n\x1a\n" + make_chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 2, 0, 0, 0))
            + make_chunk(b"IDAT", zlib.compress(pixel_rows)) + make_chunk(b"IEND", b""))


def log_in_wordpress(wp_url, wp_user, wp_password):
    """A client logged in to WordPress, or the reason it isn't."""
    http_client = HttpClient()
    http_client.send_request(f"{wp_url}/wp-login.php")
    login_status, _, _ = http_client.post_form(f"{wp_url}/wp-login.php", {
        "log": wp_user, "pwd": wp_password, "testcookie": "1"})
    if login_status != 302:
        return None, f"login answered {login_status}"
    return http_client, None


def check_wp_login(argument_map):
    # One user per client: WordPress keeps a user's sessions in one meta
    # value, which logins of the same user at once overwrite (on any
    # engine), so they would log each other out.
    admin_client, failure_text = log_in_wordpress(argument_map.wp_url, argument_map.wp_user,
                                                  argument_map.wp_password)
    if admin_client is None:
        return [failure_text] * argument_map.parallel
    _, _, nonce_bytes = admin_client.send_request(f"{argument_map.wp_url}/wp-admin/admin-ajax.php?action=rest-nonce")
    run_token = os.urandom(4).hex()
    account_items = []
    for client_index in range(argument_map.parallel):
        user_name = f"concurrency-{run_token}-{client_index}"
        password_text = "Concurrency-" + os.urandom(8).hex()
        create_status, _, create_body = admin_client.send_request(
            f"{argument_map.wp_url}/?rest_route=/wp/v2/users",
            json.dumps({"username": user_name, "password": password_text, "email": f"{user_name}@example.com",
                        "roles": ["editor"]}).encode(),
            {"X-WP-Nonce": nonce_bytes.decode().strip(), "Content-Type": "application/json"}, "POST")
        if create_status != 201:
            return [f"creating a user answered {create_status}: {create_body[:120]!r}"] * argument_map.parallel
        account_items.append((user_name, password_text))

    def run_login(client_index):
        http_client, failure_text = log_in_wordpress(argument_map.wp_url, *account_items[client_index])
        if http_client is None:
            return failure_text
        dashboard_status, _, dashboard_body = http_client.send_request(f"{argument_map.wp_url}/wp-admin/")
        if dashboard_status != 200 or b"Dashboard" not in dashboard_body:
            return f"the dashboard answered {dashboard_status}"
        return "ok"

    return run_parallel(argument_map.parallel, run_login)


def check_wp_upload(argument_map):
    http_client, failure_text = log_in_wordpress(argument_map.wp_url, argument_map.wp_user,
                                                 argument_map.wp_password)
    if http_client is None:
        return [failure_text] * argument_map.parallel
    _, _, nonce_bytes = http_client.send_request(f"{argument_map.wp_url}/wp-admin/admin-ajax.php?action=rest-nonce")
    rest_nonce = nonce_bytes.decode().strip()

    def run_upload(client_index):
        image_bytes = make_png_bytes(client_index + 1)
        upload_status, _, upload_body = http_client.send_request(
            f"{argument_map.wp_url}/?rest_route=/wp/v2/media", image_bytes, {
                "X-WP-Nonce": rest_nonce,
                "Content-Type": "image/png",
                "Content-Disposition": f"attachment; filename=nphp-concurrency-{client_index}.png",
            }, "POST")
        if upload_status != 201:
            return f"the upload answered {upload_status}: {upload_body[:120]!r}"
        media_item = json.loads(upload_body)
        source_url = media_item.get("source_url", "")
        stored_status, _, stored_bytes = HttpClient().send_request(source_url)
        if stored_status != 200 or stored_bytes != image_bytes:
            return f"the stored file differs ({stored_status}, {len(stored_bytes)} bytes)"
        return f"ok {media_item.get('id')}"

    result_items = run_parallel(argument_map.parallel, run_upload)
    # Each upload is its own attachment.
    media_id_items = [result_text.split()[1] for result_text in result_items if result_text.startswith("ok ")]
    if len(set(media_id_items)) != len(media_id_items):
        return [f"duplicate attachment id: {result_text}" for result_text in result_items]
    return ["ok" if result_text.startswith("ok ") else result_text for result_text in result_items]


def check_php_session(argument_map):
    session_name = "nphpconcurrency" + os.urandom(8).hex()
    counter_url = f"{argument_map.wp_url}/nphp-session-counter.php"

    def run_increment(_client_index):
        http_client = HttpClient()
        counter_status, _, counter_body = http_client.send_request(
            counter_url, header_map={"Cookie": f"PHPSESSID={session_name}"})
        if counter_status != 200:
            return f"the counter answered {counter_status}"
        return counter_body.decode().strip()

    result_items = run_parallel(argument_map.parallel, run_increment)
    expected_items = [str(counter_value) for counter_value in range(1, argument_map.parallel + 1)]
    if sorted(result_items, key=lambda result_text: (len(result_text), result_text)) == expected_items:
        return ["ok"] * argument_map.parallel
    return [f"counter values {result_items}"] * argument_map.parallel


def find_csrf_token(page_bytes):
    token_match = re.search(rb'name="_token" value="([^"]+)"', page_bytes)
    return token_match.group(1).decode() if token_match else ""


def check_laravel_register(argument_map):
    run_token = os.urandom(4).hex()

    def run_register(client_index):
        http_client = HttpClient()
        _, _, register_page = http_client.send_request(f"{argument_map.laravel_url}/register")
        password_text = "Concurrency-" + os.urandom(6).hex()
        register_status, _, _ = http_client.post_form(f"{argument_map.laravel_url}/register", {
            "_token": find_csrf_token(register_page),
            "name": f"Client {client_index}",
            "email": f"concurrency-{run_token}-{client_index}@example.com",
            "password": password_text,
            "password_confirmation": password_text,
        })
        if register_status != 302:
            return f"register answered {register_status}"
        dashboard_status, _, dashboard_body = http_client.send_request(f"{argument_map.laravel_url}/dashboard")
        if dashboard_status != 200 or f"Logged in as Client {client_index}".encode() not in dashboard_body:
            return f"the dashboard answered {dashboard_status}"
        return "ok"

    return run_parallel(argument_map.parallel, run_register)


def check_laravel_upload(argument_map):
    def run_upload(client_index):
        http_client = HttpClient()
        _, _, csrf_page = http_client.send_request(f"{argument_map.laravel_url}/csrf")
        file_bytes = os.urandom(1024 * 1024)
        upload_status, _, upload_body = http_client.post_multipart(
            f"{argument_map.laravel_url}/upload", {"_token": find_csrf_token(csrf_page)}, "file",
            f"upload-{client_index}.bin", file_bytes, {"Accept": "application/json"})
        if upload_status != 200:
            return f"the upload answered {upload_status}"
        upload_item = json.loads(upload_body)
        if upload_item.get("sha1") != hashlib.sha1(file_bytes).hexdigest():
            return "the stored file's sha1 differs"
        stored_status, _, stored_bytes = http_client.send_request(
            f"{argument_map.laravel_url}/uploads/{upload_item.get('name')}")
        if stored_status != 200 or stored_bytes != file_bytes:
            return f"the download differs ({stored_status})"
        return "ok"

    return run_parallel(argument_map.parallel, run_upload)


CHECK_ITEMS = (
    ("wp-login", check_wp_login, "wp_url"),
    ("wp-upload", check_wp_upload, "wp_url"),
    ("php-session", check_php_session, "wp_url"),
    ("laravel-register", check_laravel_register, "laravel_url"),
    ("laravel-upload", check_laravel_upload, "laravel_url"),
)


def parse_argument_map():
    argument_parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    argument_parser.add_argument("--wp-url")
    argument_parser.add_argument("--wp-user", default="admin")
    argument_parser.add_argument("--wp-password-file")
    argument_parser.add_argument("--laravel-url")
    argument_parser.add_argument("--parallel", type=int, default=8)
    argument_parser.add_argument("--result-file", required=True)
    argument_map = argument_parser.parse_args()
    argument_map.wp_password = ""
    if argument_map.wp_password_file:
        with open(argument_map.wp_password_file, encoding="utf-8") as password_file:
            argument_map.wp_password = password_file.read().strip()
    return argument_map


def main():
    argument_map = parse_argument_map()
    check_result_map = {}
    for check_name, check_function, url_name in CHECK_ITEMS:
        if not getattr(argument_map, url_name):
            continue
        start_time = time.monotonic()
        result_items = check_function(argument_map)
        passed_count = result_items.count("ok")
        is_passed = passed_count == argument_map.parallel
        check_result_map[check_name] = {"passed": is_passed, "succeeded": passed_count,
                                        "clients": argument_map.parallel}
        print(f"{'PASS' if is_passed else 'FAIL'} {check_name}: {passed_count}/{argument_map.parallel} clients "
              f"in {time.monotonic() - start_time:.1f} s")
        for result_text in sorted(set(result_items) - {"ok"}):
            print(f"    {result_text}")
    with open(argument_map.result_file, "w", encoding="utf-8") as result_file:
        json.dump(check_result_map, result_file, indent=2, sort_keys=True)
        result_file.write("\n")
    return 0 if all(check_result["passed"] for check_result in check_result_map.values()) else 1


if __name__ == "__main__":
    sys.exit(main())
