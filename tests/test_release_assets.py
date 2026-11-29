import json
from pathlib import Path
import re
import subprocess
import sys
import unittest


class ReleaseAssetsTest(unittest.TestCase):
    def select(self, names):
        script = (Path(__file__).parents[1] / 'install.sh').read_text()
        # Exercise the standalone installer's actual embedded asset selector.
        program = re.search(r"python3 -c '\s*(import json, sys.*?)' \"\$ARCH\"", script, re.S).group(1)
        payload = {'assets': [{'name': name, 'browser_download_url': 'https://example.invalid/' + name}
                              for name in names]}
        result = subprocess.run([sys.executable, '-c', program, 'arm64'],
                                input=json.dumps(payload), text=True, capture_output=True, check=True)
        return result.stdout.splitlines()

    def test_icons_are_selected_for_both_architectures(self):
        names = ['subtract_0.4.3_all.deb', 'subtract-settings_0.4.3_amd64.deb',
                 'subtract-settings_0.4.3_arm64.deb', 'subtract-dock-applets_0.4.3_arm64.deb',
                 'subtract-icons_0.4.3_all.deb', 'subtract-wayvnc_0.10.2-1_arm64.deb']
        urls = self.select(names)
        self.assertEqual(len(urls), 5)
        self.assertTrue(urls[1].endswith('_arm64.deb'))
        self.assertTrue(urls[3].endswith('subtract-icons_0.4.3_all.deb'))
        self.assertTrue(urls[4].endswith('_arm64.deb'))

    def test_missing_optional_asset_does_not_shift_other_packages(self):
        urls = self.select(['subtract_0.4.3_all.deb', 'subtract-icons_0.4.3_all.deb'])
        self.assertEqual(urls[1:3], ['', ''])
        self.assertTrue(urls[3].endswith('subtract-icons_0.4.3_all.deb'))
        self.assertEqual(urls[4], '')


if __name__ == '__main__':
    unittest.main()
