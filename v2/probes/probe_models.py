#!/usr/bin/env python3
"""Read-only, metadata-only probes for the configured V2 model routes."""

from __future__ import annotations

import argparse
from collections.abc import Mapping
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time
from pathlib import Path
from typing import Any
from urllib import error as urlerror
from urllib import request as urlrequest
from urllib.parse import urlsplit


MODEL_SPECS = {
    "codex": {
        "provider": "openai-codex",
        "model_display_name": "Codex GPT-6.1 Sol",
        "default_id": "gpt-6.1-sol",
        "env_id": "V2_CODEX_MODEL_ID",
        "allowed_ids": {"gpt-6.1-sol"},
    },
    "deepseek": {
        "provider": "inferhub",
        "model_display_name": "InferHub DeepSeek 4.1 Flash",
        "default_id": "deepseek-v4.1-flash",
        "env_id": "V2_INFERHUB_DEEPSEEK_MODEL_ID",
        "allowed_ids": {"deepseek-v4.1-flash"},
    },
    "kimi": {
        "provider": "inferhub",
        "model_display_name": "InferHub Kimi 3.1 Pro",
        "default_id": "combo/kimi-3-1-pro",
        "env_id": "V2_INFERHUB_KIMI_MODEL_ID",
        "allowed_ids": {"combo/kimi-3-1-pro"},
    },
}

SENSITIVE_RE = re.compile(
    r"(?i)(authorization\s*:\s*bearer\s+|bearer\s+)[^\s,]+|"
    r"([?&](?:api[_-]?key|token|secret|password)=)[^&\s]+|"
    r"((?:api[_-]?key|token|secret|password)\s*[:=]\s*)[^\s,]+"
)

# Only runtime values needed by a local Codex child are copied. Arbitrary
# environment variables, including unrelated project secrets, are excluded.
CODEX_ENV_ALLOWLIST = frozenset(
    {
        "PATH",
        "PATHEXT",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "TEMP",
        "TMP",
        "CODEX_HOME",
        "CODEX_ACCESS_TOKEN",
        "OPENAI_API_KEY",
    }
)


def base_result(spec: dict[str, Any]) -> dict[str, Any]:
    return {
        "provider": spec["provider"],
        "model_display_name": spec["model_display_name"],
        "provider_model_id": spec["default_id"],
        "status": "BLOCKED",
        "latency_ms": None,
        "request_id": None,
        "usage": None,
        "error_type": None,
        "error_message": None,
    }


def safe_text(value: Any, limit: int = 240) -> str:
    """Redact secrets and URLs after classification has already happened."""
    if value is None:
        return ""
    text = str(value)

    def redact(match: re.Match[str]) -> str:
        prefix = match.group(1) or match.group(2) or match.group(3) or ""
        return prefix + "[REDACTED]"

    text = SENSITIVE_RE.sub(redact, text)
    text = re.sub(r"https?://\S+", "[URL]", text)
    return text[:limit]


def safe_request_id(value: Any) -> str | None:
    if not isinstance(value, str) or not value.strip():
        return None
    candidate = safe_text(value.strip(), 180)
    return candidate or None


def safe_usage(value: Any) -> dict[str, int | float] | None:
    if not isinstance(value, dict):
        return None
    result: dict[str, int | float] = {}
    for key, item in value.items():
        if isinstance(key, str) and isinstance(item, (int, float)) and not isinstance(item, bool):
            result[key] = item
    return result or None


def first_env(*names: str, environ: Mapping[str, str] | None = None) -> str:
    values = os.environ if environ is None else environ
    for name in names:
        value = values.get(name, "")
        if value and value.strip():
            return value.strip()
    return ""


def inferhub_config(environ: Mapping[str, str] | None = None) -> tuple[str, str]:
    """Prefer V2 names, then support the two existing InferHub aliases."""
    return (
        first_env("V2_INFERHUB_BASE_URL", "INFERHUB_BASE_URL", environ=environ),
        first_env(
            "V2_INFERHUB_API_KEY",
            "INFERHUB_API_KEY",
            "DSH_INFERHUB_API_KEY",
            environ=environ,
        ),
    )


def classify_message(message: str, returncode: int | None = None) -> tuple[str, str]:
    lower = message.lower()
    if "timed out" in lower or "timeout" in lower:
        return "timeout", "model request timed out"
    if any(token in lower for token in ("403", "forbidden", "permission denied")):
        return "permission_denied", "provider permission was denied"
    if any(token in lower for token in ("401", "unauthorized", "authentication", "invalid api key")):
        return "authentication_failed", "provider authentication failed"
    if any(token in lower for token in ("model not found", "model_not_found", "does not exist", "unknown model")):
        return "model_not_found", "provider model was not found"
    if any(
        token in lower
        for token in ("name or service not known", "connection refused", "network", "dns", "temporarily unavailable")
    ):
        return "network_failed", "network request failed"
    if returncode is not None and returncode != 0:
        return "provider_error", "provider command failed"
    return "provider_error", "provider returned an error"


def configured_model_id(spec: dict[str, Any], environ: Mapping[str, str] | None = None) -> tuple[str | None, str | None]:
    values = os.environ if environ is None else environ
    configured = values.get(spec["env_id"], "")
    value = configured.strip() if configured.strip() else spec["default_id"]
    if value not in spec["allowed_ids"]:
        return None, "unverified_model_id"
    return value, None


def validate_endpoint(base_url: str) -> str | None:
    try:
        parsed = urlsplit(base_url)
    except ValueError:
        return None
    if (
        parsed.scheme not in {"http", "https"}
        or not parsed.netloc
        or parsed.username
        or parsed.password
        or parsed.query
        or parsed.fragment
    ):
        return None
    return base_url.rstrip("/") + "/chat/completions"


def _json_payload(raw_body: bytes) -> Any | None:
    try:
        return json.loads(raw_body.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        return None


def _payload_text(payload: Any) -> str:
    if not isinstance(payload, dict):
        return ""
    values: list[str] = []
    for key in ("type", "code", "message"):
        value = payload.get(key)
        if isinstance(value, str):
            values.append(value)
    error = payload.get("error")
    if isinstance(error, dict):
        for key in ("type", "code", "message"):
            value = error.get(key)
            if isinstance(value, str):
                values.append(value)
    return " ".join(values)


def is_explicit_model_not_found(payload: Any) -> bool:
    text = _payload_text(payload).lower()
    return any(marker in text for marker in ("model_not_found", "model not found", "unknown model", "does not exist"))


def classify_http_error(status: int, raw_body: bytes, content_type: str | None = None) -> tuple[str, str, str]:
    """Return error_type, status, and a redacted user-facing message."""
    if status == 401:
        return "authentication_failed", "FAILED", "provider authentication failed"
    if status == 403:
        return "permission_denied", "FAILED", "provider permission was denied"
    payload = _json_payload(raw_body)
    json_content = not content_type or "json" in content_type.lower()
    if payload is not None and json_content and is_explicit_model_not_found(payload):
        return "model_not_found", "BLOCKED", "provider model was not found"
    if status == 404:
        return "endpoint_error", "FAILED", "provider endpoint was not found"
    if status == 429 or status >= 500:
        return "provider_error", "FAILED", "provider returned HTTP %d" % status
    if content_type and "html" in content_type.lower():
        return "endpoint_error", "FAILED", "provider returned an HTML error"
    return "provider_error", "FAILED", "provider returned HTTP %d" % status


def _content_text(value: Any) -> str:
    if isinstance(value, str):
        return value.strip()
    if isinstance(value, list):
        parts = []
        for item in value:
            if isinstance(item, dict) and isinstance(item.get("text"), str):
                parts.append(item["text"])
        return "".join(parts).strip()
    return ""


def validate_chat_response(response_body: Any) -> tuple[bool, str, str]:
    if not isinstance(response_body, dict):
        return False, "invalid_response", "provider response was not an object"
    choices = response_body.get("choices")
    if not isinstance(choices, list) or not choices:
        return False, "invalid_response", "provider response contained no choices"
    first = choices[0]
    if not isinstance(first, dict):
        return False, "invalid_response", "provider response contained an invalid choice"
    message = first.get("message")
    content = message.get("content") if isinstance(message, dict) else first.get("text")
    if not _content_text(content):
        return False, "invalid_response", "provider response contained no assistant text"
    return True, "", ""


def _response_content_type(headers: Any) -> str:
    try:
        return headers.get_content_type()
    except (AttributeError, TypeError):
        value = headers.get("Content-Type", "") if hasattr(headers, "get") else ""
        return str(value).split(";", 1)[0].strip().lower()


def probe_inferhub(spec: dict[str, Any], timeout: float) -> dict[str, Any]:
    result = base_result(spec)
    model_id, model_error = configured_model_id(spec)
    if model_error:
        result["provider_model_id"] = None
        result["error_type"] = model_error
        result["error_message"] = "configured provider model ID is not in the verified allowlist"
        return result

    result["provider_model_id"] = model_id
    base_url, api_key = inferhub_config()
    if not base_url or not api_key:
        result["error_type"] = "missing_configuration"
        result["error_message"] = "InferHub endpoint and API key are required"
        return result

    endpoint = validate_endpoint(base_url)
    if endpoint is None:
        result["status"] = "FAILED"
        result["error_type"] = "endpoint_error"
        result["error_message"] = "InferHub endpoint URL is invalid"
        return result

    body = {
        "model": model_id,
        "messages": [{"role": "user", "content": "Return only PROBE_OK."}],
        "max_tokens": 8,
        "temperature": 0,
    }
    encoded = json.dumps(body, separators=(",", ":")).encode("utf-8")
    request = urlrequest.Request(
        endpoint,
        data=encoded,
        method="POST",
        headers={
            "Accept": "application/json",
            "Content-Type": "application/json",
            "Authorization": "Bearer " + api_key,
        },
    )

    started = time.perf_counter()
    try:
        with urlrequest.urlopen(request, timeout=timeout) as response:
            raw = response.read()
            response_headers = response.headers
            content_type = _response_content_type(response_headers)
            if (content_type and "json" not in content_type) or raw.lstrip().startswith(b"<"):
                result["latency_ms"] = round((time.perf_counter() - started) * 1000)
                result["status"] = "FAILED"
                result["error_type"] = "endpoint_error"
                result["error_message"] = "InferHub returned a non-JSON response"
                return result
            response_body = _json_payload(raw)
    except urlerror.HTTPError as exc:
        result["latency_ms"] = round((time.perf_counter() - started) * 1000)
        try:
            raw_body = exc.read()
        except Exception:
            raw_body = b""
        content_type = _response_content_type(exc.headers)
        error_type, status, message = classify_http_error(exc.code, raw_body, content_type)
        result["status"] = status
        result["error_type"] = error_type
        result["error_message"] = message
        return result
    except (socket.timeout, TimeoutError):
        result["latency_ms"] = round((time.perf_counter() - started) * 1000)
        result["status"] = "FAILED"
        result["error_type"] = "timeout"
        result["error_message"] = "InferHub request timed out"
        return result
    except urlerror.URLError as exc:
        result["latency_ms"] = round((time.perf_counter() - started) * 1000)
        if isinstance(exc.reason, (socket.timeout, TimeoutError)):
            result["error_type"] = "timeout"
            result["error_message"] = "InferHub request timed out"
        else:
            result["error_type"] = "network_failed"
            result["error_message"] = "InferHub network request failed"
        result["status"] = "FAILED"
        return result
    except (ValueError, OSError) as exc:
        result["latency_ms"] = round((time.perf_counter() - started) * 1000)
        result["status"] = "FAILED"
        result["error_type"] = "endpoint_error" if isinstance(exc, ValueError) else "network_failed"
        result["error_message"] = "InferHub endpoint request failed"
        return result

    result["latency_ms"] = round((time.perf_counter() - started) * 1000)
    result["request_id"] = safe_request_id(
        response_headers.get("x-request-id") or response_headers.get("request-id")
    )
    if isinstance(response_body, dict):
        result["request_id"] = result["request_id"] or safe_request_id(response_body.get("id"))
        result["usage"] = safe_usage(response_body.get("usage"))
    valid, error_type, message = validate_chat_response(response_body)
    if valid:
        result["status"] = "SUCCESS"
        return result
    result["status"] = "FAILED"
    result["error_type"] = error_type
    result["error_message"] = message
    return result


def resolved_command() -> list[str] | None:
    configured = os.environ.get("V2_CODEX_COMMAND", "codex").strip()
    path = shutil.which(configured) or (configured if Path(configured).exists() else None)
    if not path:
        return None

    suffix = Path(path).suffix.lower()
    if suffix == ".ps1":
        prefix = ["powershell", "-NoProfile", "-File", str(path)]
    elif suffix in {".cmd", ".bat"}:
        prefix = ["cmd", "/d", "/c", str(path)]
    else:
        prefix = [str(path)]
    return prefix


def build_child_env(environ: Mapping[str, str] | None = None) -> dict[str, str]:
    values = os.environ if environ is None else environ
    return {name: values[name] for name in CODEX_ENV_ALLOWLIST if name in values}


def _event_has_assistant_text(event: dict[str, Any]) -> bool:
    candidates: list[Any] = [event]
    item = event.get("item")
    if isinstance(item, dict):
        candidates.append(item)
    for candidate in candidates:
        if not isinstance(candidate, dict):
            continue
        event_type = candidate.get("type")
        if event_type in {"agent_message", "assistant_message", "message"}:
            if _content_text(candidate.get("text") or candidate.get("content")):
                return True
        if candidate.get("role") == "assistant" and _content_text(candidate.get("content")):
            return True
    return False


def parse_codex_events(stdout: str) -> tuple[str | None, dict[str, int | float] | None, bool, bool]:
    request_id = None
    usage = None
    has_error = False
    has_assistant_text = False
    for line in stdout.splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if not isinstance(event, dict):
            continue
        if event.get("type") == "error":
            has_error = True
        has_assistant_text = has_assistant_text or _event_has_assistant_text(event)
        request_id = request_id or safe_request_id(event.get("request_id") or event.get("thread_id"))
        usage = usage or safe_usage(event.get("usage"))
    return request_id, usage, has_error, has_assistant_text


def codex_output_success(stdout: str, returncode: int) -> bool:
    _, _, has_error, has_assistant_text = parse_codex_events(stdout)
    return returncode == 0 and not has_error and has_assistant_text


def probe_codex(spec: dict[str, Any], timeout: float, repo_root: Path) -> dict[str, Any]:
    result = base_result(spec)
    model_id, model_error = configured_model_id(spec)
    if model_error:
        result["provider_model_id"] = None
        result["error_type"] = model_error
        result["error_message"] = "configured provider model ID is not in the verified allowlist"
        return result

    result["provider_model_id"] = model_id
    command = resolved_command()
    if command is None:
        result["error_type"] = "cli_unavailable"
        result["error_message"] = "Codex CLI command is unavailable"
        return result

    args = command + [
        "exec",
        "--model",
        model_id,
        "--sandbox",
        "read-only",
        "--ephemeral",
        "--skip-git-repo-check",
        "--json",
        "-C",
        str(repo_root),
        "Return only PROBE_OK.",
    ]

    started = time.perf_counter()
    try:
        completed = subprocess.run(
            args,
            cwd=str(repo_root),
            env=build_child_env(),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired:
        result["latency_ms"] = round((time.perf_counter() - started) * 1000)
        result["status"] = "FAILED"
        result["error_type"] = "timeout"
        result["error_message"] = "Codex CLI request timed out"
        return result
    except OSError:
        result["latency_ms"] = round((time.perf_counter() - started) * 1000)
        result["error_type"] = "cli_unavailable"
        result["error_message"] = "Codex CLI could not be started"
        return result

    # Analyze complete stdout/stderr before producing a redacted summary.
    stdout = completed.stdout or ""
    stderr = completed.stderr or ""
    combined = stdout + "\n" + stderr
    result["latency_ms"] = round((time.perf_counter() - started) * 1000)
    request_id, usage, has_error, has_assistant_text = parse_codex_events(stdout)
    result["request_id"] = request_id
    result["usage"] = usage

    if codex_output_success(stdout, completed.returncode):
        result["status"] = "SUCCESS"
        return result

    if completed.returncode == 0 and not has_error and not has_assistant_text:
        result["status"] = "FAILED"
        result["error_type"] = "invalid_response"
        result["error_message"] = "Codex returned no assistant text"
        return result

    # Classification sees the complete unredacted process output in memory.
    # Only the fixed, redacted summary is returned to the caller.
    error_type, message = classify_message(combined, completed.returncode)
    result["status"] = "BLOCKED" if error_type in {"model_not_found", "unverified_model_id"} else "FAILED"
    result["error_type"] = error_type
    result["error_message"] = message
    return result


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--only", choices=("codex", "deepseek", "kimi", "all"), default="all")
    parser.add_argument(
        "--timeout",
        type=float,
        default=float(os.environ.get("V2_PROBE_TIMEOUT_SECONDS", "30")),
    )
    parser.add_argument(
        "--strict-exit",
        action="store_true",
        help="return non-zero when any selected probe is FAILED or BLOCKED",
    )
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    repo_root = args.repo_root.resolve()
    selected = ("codex", "deepseek", "kimi") if args.only == "all" else (args.only,)
    results = []

    for name in selected:
        spec = MODEL_SPECS[name]
        if name == "codex":
            result = probe_codex(spec, args.timeout, repo_root)
        else:
            result = probe_inferhub(spec, args.timeout)
        results.append(result)
        print(json.dumps(result, ensure_ascii=False, sort_keys=True, separators=(",", ":")))

    if args.strict_exit and any(item["status"] in {"FAILED", "BLOCKED"} for item in results):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
