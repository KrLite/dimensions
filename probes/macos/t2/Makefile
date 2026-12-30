SHELL := /bin/sh
BUILD := build
BIN := $(BUILD)/t2_probe
APP := $(BUILD)/T2IOSurfaceProbe.app
CFLAGS := -fobjc-arc -fblocks -O2 -Wall -Wextra -mmacosx-version-min=13.0
FRAMEWORKS := -framework AppKit -framework Foundation -framework IOSurface -framework Metal -framework QuartzCore

.PHONY: all self-test metal-test demo fallback package clean
all: $(BIN)

$(BIN): t2_probe.m
	@mkdir -p $(BUILD)
	xcrun clang $(CFLAGS) $< -o $@ $(FRAMEWORKS)

self-test: $(BIN)
	$(BIN) self-test

metal-test: $(BIN)
	$(BIN) self-test --metal

demo: $(BIN)
	$(BIN) demo

fallback: $(BIN)
	$(BIN) fallback

package: $(BIN) Info.plist
	@rm -rf $(APP) $(BUILD)/T2IOSurfaceProbe.zip
	@mkdir -p $(APP)/Contents/MacOS
	@cp $(BIN) $(APP)/Contents/MacOS/t2_probe
	@cp Info.plist $(APP)/Contents/Info.plist
	@cd $(BUILD) && ditto -c -k --keepParent T2IOSurfaceProbe.app T2IOSurfaceProbe.zip
	@printf '%s\n' '$(BUILD)/T2IOSurfaceProbe.zip'

clean:
	rm -rf $(BUILD)
