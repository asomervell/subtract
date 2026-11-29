.PHONY: build deb icons-deb apply revert branding revert-branding settings settings-deb install-settings-user dock-applets dock-applets-deb install-dock-applets-user clean

build:
	python3 scripts/build_configs.py

deb: build
	bash scripts/build_deb.sh

icons-deb:
	bash scripts/build_icons_deb.sh

apply: build
	bash bin/subtract-apply

revert:
	bash bin/subtract-revert

branding: build
	sudo bash bin/subtract-branding --apply

revert-branding:
	sudo bash bin/subtract-branding --revert

settings:
	@if [ -f "$$HOME/.cargo/env" ]; then . "$$HOME/.cargo/env"; fi && cd settings && cargo build --release

settings-deb: settings
	bash scripts/build_settings_deb.sh

install-settings-user: settings
	install -Dm 0755 settings/target/release/subtract-settings "$$HOME/.local/bin/subtract-settings"
	install -Dm 0644 settings/resources/com.subtract.Settings.desktop "$$HOME/.local/share/applications/com.subtract.Settings.desktop"
	install -Dm 0644 settings/resources/icons/hicolor/scalable/apps/com.subtract.Settings.svg "$$HOME/.local/share/icons/hicolor/scalable/apps/com.subtract.Settings.svg"
	sed -i "s|^Exec=subtract-settings|Exec=$$HOME/.local/bin/subtract-settings|" "$$HOME/.local/share/applications/com.subtract.Settings.desktop"
	command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$$HOME/.local/share/applications" || true

dock-applets:
	bash scripts/build_dock_applets.sh --build-only

dock-applets-deb: dock-applets
	bash scripts/build_dock_applets_deb.sh

install-dock-applets-user:
	bash scripts/build_dock_applets.sh --install-user

clean:
	rm -rf generated build dist preview.html settings/target
