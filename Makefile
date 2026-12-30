# TLIG Benchmark
#
#   make                  build (as your normal user)
#   sudo make install     install to /usr/local
#   sudo make uninstall   remove it again
#   make install-user     install to ~/.local instead, no sudo
#   make uninstall-user
#   make test
#   make test-cli         run the finished program and check what it prints
#
# Packagers: install honours DESTDIR= and PREFIX=.

PREFIX ?= /usr/local
DESTDIR ?=

# The Blood compiler and the Clang that finds wgpu-native. By default they are
# downloaded into .toolchain (see scripts/toolchain.sh); set both to use your own.
TOOLCHAIN := $(CURDIR)/.toolchain
BLOOD ?= $(TOOLCHAIN)/blood/blood
CLANG ?= $(TOOLCHAIN)/bin/clang
RUN_BLOOD = BLOOD_TOOLCHAIN=local BLOOD_CC='$(CLANG)' '$(BLOOD)'

BIN := tlig-benchmark
ID := io.github.thelinuxitguy.TligBenchmark
SHARE := $(DESTDIR)$(PREFIX)/share/$(BIN)
APPS := $(DESTDIR)$(PREFIX)/share/applications
ICONS := $(DESTDIR)$(PREFIX)/share/icons/hicolor
MIME := $(DESTDIR)$(PREFIX)/share/mime
# A running desktop, such as Cinnamon, only watches the menu folders that were there at login.
# Where /usr/local had none yet, a link in this one makes the app appear in the menu at once.
MENU_LINK := /usr/share/applications/$(ID).desktop

.PHONY: all toolchain build test test-cli lint install uninstall install-user uninstall-user clean distclean

all: build

toolchain:
ifeq ($(BLOOD),$(TOOLCHAIN)/blood/blood)
	@scripts/toolchain.sh '$(TOOLCHAIN)'
endif

build: toolchain
	@mkdir -p build
	$(RUN_BLOOD) build -o build/$(BIN)

test: toolchain
	$(RUN_BLOOD) test

# Keeps its settings and recordings apart from yours.
test-cli:
	@test -x build/$(BIN) || { echo "Run 'make' first."; exit 1; }
	scripts/test-cli.sh build/$(BIN)

lint: toolchain
	$(RUN_BLOOD) check
	$(RUN_BLOOD) lint

# install never builds, so "sudo make install" can't leave root-owned files in build/.
install:
	@test -x build/$(BIN) || { echo "Run 'make' first, as your normal user."; exit 1; }
	install -Dm755 build/$(BIN) $(DESTDIR)$(PREFIX)/bin/$(BIN)
	install -d $(SHARE)/fonts
	install -m644 assets/channel.png assets/remote.html $(SHARE)
	install -m644 assets/fonts/* $(SHARE)/fonts
	install -Dm644 data/$(ID).svg $(ICONS)/scalable/apps/$(ID).svg
	install -Dm644 data/$(ID).xml $(MIME)/packages/$(ID).xml
	@link=no; \
	if [ "$(APPS)" = /usr/local/share/applications ] && [ ! -d $(APPS) ] && [ -d /usr/share/applications ] && [ ! -e $(MENU_LINK) ]; then link=yes; fi; \
	set -ex; \
	install -d $(APPS); \
	sed 's|^Exec=$(BIN)|Exec=$(PREFIX)/bin/$(BIN)|; s|^Icon=.*|Icon=$(PREFIX)/share/icons/hicolor/scalable/apps/$(ID).svg|' data/$(ID).desktop > $(APPS)/$(ID).desktop; \
	chmod 644 $(APPS)/$(ID).desktop; \
	if [ $$link = yes ]; then ln -sfn $(APPS)/$(ID).desktop $(MENU_LINK); fi
	@if [ -z "$(DESTDIR)" ]; then \
		update-desktop-database -q $(APPS) 2>/dev/null || true; \
		gtk-update-icon-cache -q -t $(ICONS) 2>/dev/null || true; \
		update-mime-database $(MIME) 2>/dev/null || true; \
	fi

uninstall:
	@if [ "$$(readlink $(MENU_LINK))" = "$(APPS)/$(ID).desktop" ]; then unlink $(MENU_LINK); fi
	rm -rf $(SHARE)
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
	rm -rf build

distclean: clean
	rm -rf .toolchain
