# TLIG Benchmark
#
#   make                  build (as your normal user)
#   sudo make install     install to /usr/local
#   sudo make uninstall   remove it again
#   make install-user     install to ~/.local instead, no sudo
#   make uninstall-user
#   make test
#
# Packagers: install honours DESTDIR= and PREFIX=.

PREFIX ?= /usr/local
DESTDIR ?=
CARGO ?= cargo

BIN := tlig-benchmark
ID := io.github.thelinuxitguy.TligBenchmark
APPS := $(DESTDIR)$(PREFIX)/share/applications
ICONS := $(DESTDIR)$(PREFIX)/share/icons/hicolor
MIME := $(DESTDIR)$(PREFIX)/share/mime

.PHONY: all build test install uninstall install-user uninstall-user clean

all: build

build:
	$(CARGO) build --release --locked

# Tests keep their settings and keys apart from yours.
test:
	XDG_DATA_HOME=$(CURDIR)/target/test-home XDG_CONFIG_HOME=$(CURDIR)/target/test-home $(CARGO) test --locked

# install never builds, so "sudo make install" can't leave root-owned files in target/.
install:
	@test -x target/release/$(BIN) || { echo "Run 'make' first, as your normal user."; exit 1; }
	install -Dm755 target/release/$(BIN) $(DESTDIR)$(PREFIX)/bin/$(BIN)
	install -d $(APPS)
	sed 's|^Exec=$(BIN)|Exec=$(PREFIX)/bin/$(BIN)|' data/$(ID).desktop > $(APPS)/$(ID).desktop
	chmod 644 $(APPS)/$(ID).desktop
	install -Dm644 data/$(ID).svg $(ICONS)/scalable/apps/$(ID).svg
	install -Dm644 data/$(ID).xml $(MIME)/packages/$(ID).xml
	@if [ -z "$(DESTDIR)" ]; then \
		update-desktop-database -q $(APPS) 2>/dev/null || true; \
		gtk-update-icon-cache -q -t $(ICONS) 2>/dev/null || true; \
		update-mime-database $(MIME) 2>/dev/null || true; \
	fi

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/$(BIN) $(APPS)/$(ID).desktop $(ICONS)/scalable/apps/$(ID).svg $(MIME)/packages/$(ID).xml
	@if [ -z "$(DESTDIR)" ]; then \
		update-desktop-database -q $(APPS) 2>/dev/null || true; \
		gtk-update-icon-cache -q -t $(ICONS) 2>/dev/null || true; \
		update-mime-database $(MIME) 2>/dev/null || true; \
	fi

install-user:
	$(MAKE) install PREFIX=$(HOME)/.local

uninstall-user:
	$(MAKE) uninstall PREFIX=$(HOME)/.local

clean:
	$(CARGO) clean
