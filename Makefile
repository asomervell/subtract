.PHONY: build deb apply revert clean

build:
	python3 scripts/build_configs.py

deb: build
	bash scripts/build_deb.sh

apply: build
	bash bin/clean-cosmic-apply

revert:
	bash bin/clean-cosmic-revert

clean:
	rm -rf generated build dist preview.html
