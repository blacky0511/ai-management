import contextlib
import io
import os
import unittest
from unittest import mock

import probe_models


class ProbeClassificationTests(unittest.TestCase):
    def test_http_401_is_authentication_failed(self):
        error_type, status, _ = probe_models.classify_http_error(
            401, b'{"error":{"message":"bad key"}}', "application/json"
        )
        self.assertEqual((error_type, status), ("authentication_failed", "FAILED"))

    def test_http_403_is_permission_denied(self):
        error_type, status, _ = probe_models.classify_http_error(
            403, b'{"error":{"message":"forbidden"}}', "application/json"
        )
        self.assertEqual((error_type, status), ("permission_denied", "FAILED"))

    def test_html_404_is_endpoint_error(self):
        error_type, status, _ = probe_models.classify_http_error(
            404, b"<html><body>Not Found</body></html>", "text/html"
        )
        self.assertEqual((error_type, status), ("endpoint_error", "FAILED"))

    def test_explicit_json_model_not_found_is_model_not_found(self):
        error_type, status, _ = probe_models.classify_http_error(
            404,
            b'{"error":{"type":"model_not_found","message":"model does not exist"}}',
            "application/json",
        )
        self.assertEqual((error_type, status), ("model_not_found", "BLOCKED"))

    def test_html_content_type_does_not_become_model_not_found(self):
        error_type, status, _ = probe_models.classify_http_error(
            404,
            b'{"error":{"type":"model_not_found"}}',
            "text/html",
        )
        self.assertEqual((error_type, status), ("endpoint_error", "FAILED"))

    def test_empty_choices_are_not_success(self):
        valid, error_type, _ = probe_models.validate_chat_response({"choices": []})
        self.assertFalse(valid)
        self.assertEqual(error_type, "invalid_response")

    def test_empty_assistant_text_is_not_success(self):
        valid, error_type, _ = probe_models.validate_chat_response(
            {"choices": [{"message": {"role": "assistant", "content": ""}}]}
        )
        self.assertFalse(valid)
        self.assertEqual(error_type, "invalid_response")

    def test_empty_codex_output_is_not_success(self):
        self.assertFalse(probe_models.codex_output_success("", 0))

    def test_invalid_model_id_is_not_replaced(self):
        spec = probe_models.MODEL_SPECS["codex"]
        model_id, error_type = probe_models.configured_model_id(
            spec, {"V2_CODEX_MODEL_ID": "gpt-6.2-sol"}
        )
        self.assertIsNone(model_id)
        self.assertEqual(error_type, "unverified_model_id")

    def test_inferhub_aliases_are_supported(self):
        base_url, api_key = probe_models.inferhub_config(
            {
                "V2_INFERHUB_BASE_URL": "",
                "INFERHUB_BASE_URL": "https://alias.example",
                "V2_INFERHUB_API_KEY": "",
                "DSH_INFERHUB_API_KEY": "alias-secret",
            }
        )
        self.assertEqual(base_url, "https://alias.example")
        self.assertEqual(api_key, "alias-secret")

    def test_child_env_has_no_arbitrary_secret(self):
        child = probe_models.build_child_env(
            {
                "PATH": "path",
                "CODEX_ACCESS_TOKEN": "allowed-secret",
                "RANDOM_PROJECT_SECRET": "must-not-pass",
                "DSH_INFERHUB_API_KEY": "must-not-pass",
            }
        )
        self.assertEqual(child["CODEX_ACCESS_TOKEN"], "allowed-secret")
        self.assertNotIn("RANDOM_PROJECT_SECRET", child)
        self.assertNotIn("DSH_INFERHUB_API_KEY", child)

    def test_secret_redaction_does_not_return_secret_value(self):
        redacted = probe_models.safe_text("Authorization: Bearer super-secret-token")
        self.assertNotIn("super-secret-token", redacted)
        self.assertIn("[REDACTED]", redacted)


class StrictExitTests(unittest.TestCase):
    def test_strict_exit_returns_nonzero_for_blocked(self):
        blocked = {
            "provider": "inferhub",
            "model_display_name": "test",
            "provider_model_id": "test",
            "status": "BLOCKED",
            "latency_ms": None,
            "request_id": None,
            "usage": None,
            "error_type": "missing_configuration",
            "error_message": "configuration required",
        }
        output = io.StringIO()
        with mock.patch.object(probe_models, "probe_inferhub", return_value=blocked), mock.patch(
            "sys.argv", ["probe_models.py", "--only", "deepseek", "--strict-exit"]
        ), contextlib.redirect_stdout(output):
            exit_code = probe_models.main()
        self.assertNotEqual(exit_code, 0)
        self.assertIn('"status":"BLOCKED"', output.getvalue())


if __name__ == "__main__":
    unittest.main()
