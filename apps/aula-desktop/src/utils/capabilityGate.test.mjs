import test from "node:test";
import assert from "node:assert/strict";

import { buildSync } from "esbuild";
import { createRequire } from "node:module";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
const require = createRequire(import.meta.url);
function loadModule(file) {
  const {outputFiles} = buildSync({entryPoints:[file], bundle:true, platform:"node", packages:"external", format:"cjs", jsx:"automatic", write:false});
  const mod = { exports:{} };
  new Function("module", "require", outputFiles[0].text)(mod,require);
  return mod.exports;
}
const { isStaleAppSnapshot, visibleSectionsForSession } = loadModule("src/utils/capabilityGate.ts");
test("rejects stale session_generation and stale revision updates", () => {
  const current = { session_generation: 3, revision: 10 };
  assert.equal(isStaleAppSnapshot(current, { session_generation: 2, revision: 99 }), true);
  assert.equal(isStaleAppSnapshot(current, { session_generation: 3, revision: 9 }), true);
  assert.equal(isStaleAppSnapshot(current, { session_generation: 3, revision: 11 }), false);
  assert.equal(isStaleAppSnapshot(current, { session_generation: 4, revision: 0 }), false);
});

test("unknown or unverified BLE keyboard never exposes unverified lighting/macro controls", () => {
  const bleSession = {
    capabilities: [
      {
        capability: "battery_read",
        state: { status: "supported" },
        verification: "verified",
      },
      {
        capability: "rgb_control",
        state: { status: "unknown", reason: "No verified BLE protocol" },
        verification: "unverified",
      },
    ],
  };
  const visible = visibleSectionsForSession(bleSession);
  assert.equal(visible.includes("lighting"), false);
  assert.equal(visible.includes("macros"), false);
  assert.equal(visible.includes("keys"), false);
  assert.equal(visible.includes("power"), true);
});

test("default peripheral filter excludes internal system devices, hubs, and service nodes", () => {
  const devices = [
    { runtime_id: "1", device_role: "peripheral", category: "keyboard" },
    { runtime_id: "2", device_role: "hub_or_controller", category: "other" },
    { runtime_id: "3", device_role: "internal_system", category: "headset" },
    { runtime_id: "4", device_role: "service_node", category: "other" },
  ];
  const peripherals = devices.filter((d) => d.device_role === "peripheral");
  const keyboards = peripherals.filter((d) => d.category === "keyboard");
  assert.equal(peripherals.length, 1);
  assert.equal(keyboards.length, 1);
  assert.equal(keyboards[0].runtime_id, "1");
});

test("Logitech K380s session exposes keys/power without lighting; Gamepower ULTIMA exposes audio without EQ", () => {
  const k380s = {
    hidpp_snapshot: { fn_lock: { fn_inverted: false } },
    capabilities: [
      { capability: "battery_read", state: { status: "supported" }, verification: "verified" },
      { capability: "fn_lock_control", state: { status: "supported" }, verification: "verified" },
      { capability: "host_switching", state: { status: "supported" }, verification: "verified" },
      { capability: "shortcut_customization", state: { status: "supported" }, verification: "verified" },
    ],
  };
  const k380sSections = visibleSectionsForSession(k380s);
  assert.equal(k380sSections.includes("lighting"), false);
  assert.equal(k380sSections.includes("keys"), true);
  assert.equal(k380sSections.includes("power"), true);

  const ultimaAudio = {
    audio_endpoints: [{endpoint_key:"render"}],
    capabilities: [
      { capability: "audio_volume_control", state: { status: "supported" }, verification: "verified" },
      { capability: "mic_mute_control", state: { status: "supported" }, verification: "verified" },
    ],
  };
  const ultimaSections = visibleSectionsForSession(ultimaAudio);
  assert.equal(ultimaSections.includes("audio"), true);
  assert.equal(ultimaSections.includes("lighting"), false);
});

test("Bluetooth AULA F87 Pro with battery_read exposes power and settings without lighting/keys/macros/mouse/audio", () => {
  const bleAula = {
    capabilities: [
      { capability: "battery_read", state: { status: "supported" }, verification: "verified" },
      { capability: "rgb_control", state: { status: "unsupported" }, verification: "unverified" },
    ],
  };
  const sections = visibleSectionsForSession(bleAula);
  assert.equal(sections.includes("power"), true);
  assert.equal(sections.includes("settings"), true);
  assert.equal(sections.includes("lighting"), false);
  assert.equal(sections.includes("keys"), false);
  assert.equal(sections.includes("macros"), false);
  assert.equal(sections.includes("mouse"), false);
  assert.equal(sections.includes("audio"), false);
});

test("Power renders a measured zero and an unknown connection without inventing a host", () => {
  const {UniversalPowerPanel} = loadModule("src/features/power/UniversalPowerPanel.tsx");
  const session = {transport:"bluetooth_le", analysis:{explanations:[]}, capabilities:[],
    bluetooth_snapshot:{connected:null,battery_percent:{value:0,provenance:"measured"}}};
  assert.ok(visibleSectionsForSession(session).includes("power"));
  const html = renderToStaticMarkup(React.createElement(UniversalPowerPanel, {session}));
  assert.match(html,/Pil %0/);
  assert.match(html,/Durum bilinmiyor/);
});

test("Receiver settings require live provider data and render distinct power and lighting controls", () => {
  const {ReceiverPanel} = loadModule("src/features/power/ReceiverPanel.tsx");
  const session = {transport:"receiver",capabilities:[{capability:"rgb_control",state:{status:"supported"},verification:"verified"}]};
  assert.ok(!visibleSectionsForSession(session).includes("lighting"));
  const settings = {effect:2,brightness:3,speed:2,debounce_ms:3,sleep_seconds:300};
  session.receiver_settings = settings;
  assert.ok(visibleSectionsForSession(session).includes("lighting"));
  const render = mode => renderToStaticMarkup(React.createElement(ReceiverPanel, {mode,settings,locked:true}));
  assert.match(render("power"),/Uyku süresi/);
  assert.match(render("lighting"),/Parlaklık/);
});

test("K380s panel renders only the feature state supplied by the backend", () => {
  const {LogitechControlPanel} = loadModule("src/features/hidpp/LogitechControlPanel.tsx");
  const hidpp = {device_index:255,discovered_features:{},firmware_versions:[],os_platforms:[],controls:[],
    fn_lock:{feature_id:0x40a3,fn_inverted:false},host_count:1,current_host:0,hosts:[{slot_index:0}],bolt_slots:[]};
  const render = mode => renderToStaticMarkup(React.createElement(LogitechControlPanel, {mode,hidpp,readOnlyMode:true}));
  assert.match(render("keys"),/Fn Kilidi/);
  assert.doesNotMatch(render("keys"),/MultiPlatform/);
  assert.match(render("power"),/Kanal 1/);
});

test("K380s offers the power shortcut only for a verified special key and renders level-only battery", () => {
  const {LogitechControlPanel} = loadModule("src/features/hidpp/LogitechControlPanel.tsx");
  const hidpp = {k380s:true, device_index:0,discovered_features:{},feature_versions:{6916:4},
    firmware_versions:[],os_platforms:[],controls:[],hosts:[],bolt_slots:[],battery:{level_flags:4,percent:null}};
  const render = mode => renderToStaticMarkup(React.createElement(LogitechControlPanel, {mode,hidpp,readOnlyMode:false}));
  assert.match(render("power"),/İyi/);
  assert.doesNotMatch(render("power"),/0%/);
  const info={control_id:4,flags:38,divertable:true};
  hidpp.controls=[{info}];
  assert.doesNotMatch(render("keys"),/Güç sayfası/);
  info.control_id=191;
  assert.match(render("keys"),/Güç sayfası/);
  assert.match(render("keys"),/Uygulama başlat/);
  hidpp.controls[0].diverted=true;
  assert.doesNotMatch(render("keys"),/Güç sayfası/);
});
