APP := build/Declutter.app
ICON := build/Declutter.icns
BIN := $(APP)/Contents/MacOS
TARGET := aarch64-apple-darwin
MAC := arm64-apple-macosx14.0
export MACOSX_DEPLOYMENT_TARGET := 14.0
export CARGO_TARGET_DIR := $(CURDIR)/target
LIB := target/$(TARGET)/release/libdeclutter_mac.a
SOURCES := App/Model.swift App/Tiles.swift
FLAGS := -swift-version 5 -import-objc-header Bridge.h
NATIVE := build/processes.o $(LIB) -lproc -framework Security -framework CoreFoundation

.PHONY: app run test native

app: native $(ICON)
	mkdir -p "$(BIN)" "$(APP)/Contents/Resources"
	cp "$(ICON)" "$(APP)/Contents/Resources/"
	cp Info.plist "$(APP)/Contents/"
	xcrun swiftc -target $(MAC) -O $(SWIFT_EXTRA_FLAGS) $(FLAGS) App/*.swift $(NATIVE) -o "$(BIN)/Declutter"
	codesign --force --sign - "$(APP)"
	codesign --verify "$(APP)"

build/Icon.png: Icon.swift
	mkdir -p build
	xcrun swift -module-cache-path build/ModuleCache "$<" "$@"

$(ICON): build/Icon.png Makefile
	mkdir -p build/Declutter.iconset
	@set -e; for size in 16 32 128 256 512; do \
		base="build/Declutter.iconset/icon_$${size}x$${size}"; \
		sips -z "$$size" "$$size" "$<" --out "$$base.png" >/dev/null; \
		double=$$((size * 2)); \
		sips -z "$$double" "$$double" "$<" --out "$$base@2x.png" >/dev/null; \
	done
	iconutil -c icns build/Declutter.iconset -o "$@"

run: app
	open "$(APP)"

native:
	@test "$$(uname -s)-$$(uname -m)" = Darwin-arm64 || { echo "Requires an Apple Silicon Mac running natively."; exit 1; }
	mkdir -p build
	cargo build --release --locked --target $(TARGET)
	xcrun clang -target $(MAC) -Wall -O2 -c Processes.c -o build/processes.o

ifeq ($(shell uname -s),Darwin)
test: app
	xcrun swiftc -target $(MAC) $(FLAGS) $(SOURCES) Tests/main.swift $(NATIVE) -o build/tests
	build/tests
else
test:
	mkdir -p build
	cargo build --locked
	$(CC) -c Tests/Stub.c -o build/stub.o
	swiftc $(FLAGS) $(SOURCES) Tests/main.swift build/stub.o target/debug/libdeclutter_mac.a -o build/tests
	build/tests
	swiftc -parse App/*.swift
endif
