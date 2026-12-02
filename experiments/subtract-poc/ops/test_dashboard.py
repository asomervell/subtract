import unittest
from types import SimpleNamespace
from unittest.mock import Mock

from poc import dashboard_settings


class DashboardConfigurationTests(unittest.TestCase):
    def setUp(self):
        self.project = SimpleNamespace(account="123456789012", put_parameter=Mock())
        self.digest = "sha256:" + "a" * 64
        self.config = {
            "GOOGLE_CLIENT_ID": "test-client.apps.googleusercontent.com",
            "GOOGLE_CLIENT_SECRET": "test-client-secret-for-validation",
            "SUBTRACT_BETA_EMAILS": "tester@example.invalid",
        }

    def test_personal_pilot_keeps_its_tester_and_secret_in_parameter_store(self):
        settings = dashboard_settings(self.project, self.digest, self.config, personal_pilot=True)
        self.assertEqual(settings["dashboard_environment"], {
            "GOOGLE_CLIENT_ID": self.config["GOOGLE_CLIENT_ID"],
        })
        self.assertEqual(set(settings["dashboard_secret_parameters"]), {
            "APP_KEY", "DATABASE_URL", "GOOGLE_CLIENT_SECRET", "SUBTRACT_BETA_EMAILS",
        })
        self.project.put_parameter.assert_any_call(
            "/subtract-poc/runtime/subtract-beta-emails",
            self.config["SUBTRACT_BETA_EMAILS"], overwrite=True,
        )

    def test_personal_pilot_rejects_multiple_testers_before_writing_secrets(self):
        config = {**self.config, "SUBTRACT_BETA_EMAILS": "tester@example.invalid,second@example.invalid"}
        with self.assertRaises(ValueError):
            dashboard_settings(self.project, self.digest, config, personal_pilot=True)
        self.project.put_parameter.assert_not_called()

    def test_personal_pilot_can_offer_the_notarized_mac_app_without_checkout(self):
        settings = dashboard_settings(
            self.project, self.digest, self.config, personal_pilot=True, notarized_mac=True,
        )
        self.assertIn("MAC_DOWNLOAD_FILE", settings["dashboard_environment"])
        self.assertNotIn("STRIPE_TEST_PRICE_ID", settings["dashboard_environment"])
        self.assertNotIn("STRIPE_TEST_SECRET_KEY", settings["dashboard_secret_parameters"])

    def test_preview_requires_an_invite_only_pilot(self):
        with self.assertRaises(ValueError):
            dashboard_settings(self.project, self.digest, self.config, personal_pilot=False, preview_mac=True)
        self.project.put_parameter.assert_not_called()
        settings = dashboard_settings(self.project, self.digest, self.config, personal_pilot=True, preview_mac=True)
        self.assertTrue(settings["dashboard_environment"]["MAC_DOWNLOAD_FILE"].endswith("-Preview-Apple-Silicon.zip"))
        self.assertNotIn("STRIPE_TEST_SECRET_KEY", settings["dashboard_secret_parameters"])

    def test_team_pilot_accepts_multiple_invites_without_checkout(self):
        config = {**self.config, "SUBTRACT_BETA_EMAILS": "tester@example.invalid, teammate@example.invalid"}
        settings = dashboard_settings(
            self.project, self.digest, config, personal_pilot=False, team_pilot=True, preview_mac=True,
        )
        self.assertTrue(settings["dashboard_environment"]["MAC_DOWNLOAD_FILE"].endswith("-Preview-Apple-Silicon.zip"))
        self.assertTrue(all(not key.startswith("STRIPE_") for key in settings["dashboard_environment"]))
        self.assertTrue(all(not key.startswith("STRIPE_") for key in settings["dashboard_secret_parameters"]))
        self.project.put_parameter.assert_any_call(
            "/subtract-poc/runtime/subtract-beta-emails", config["SUBTRACT_BETA_EMAILS"], overwrite=True,
        )

    def test_personal_and_team_pilots_are_mutually_exclusive(self):
        with self.assertRaises(ValueError):
            dashboard_settings(self.project, self.digest, self.config, personal_pilot=True, team_pilot=True)
        self.project.put_parameter.assert_not_called()

    def test_team_deployment_requires_complete_checkout_configuration(self):
        with self.assertRaises(ValueError):
            dashboard_settings(self.project, self.digest, self.config, personal_pilot=False, notarized_mac=True)
        self.project.put_parameter.assert_not_called()

        config = {
            **self.config, "STRIPE_TEST_SECRET_KEY": "sk_test_" + "a" * 24,
            "STRIPE_TEST_WEBHOOK_SECRET": "whsec_" + "a" * 24,
            "STRIPE_TEST_PRICE_ID": "price_" + "a" * 16,
        }
        with self.assertRaises(ValueError):
            dashboard_settings(self.project, self.digest, config, personal_pilot=False)
        self.project.put_parameter.assert_not_called()
        settings = dashboard_settings(
            self.project, self.digest, config, personal_pilot=False, notarized_mac=True,
        )
        self.assertIn("MAC_DOWNLOAD_FILE", settings["dashboard_environment"])
        self.assertIn("STRIPE_TEST_WEBHOOK_SECRET", settings["dashboard_secret_parameters"])
