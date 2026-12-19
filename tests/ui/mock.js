// SPDX-License-Identifier: GPL-3.0-or-later
// Nachgebildetes Tauri-Backend, um die Oberfläche im Browser zu testen.
// serve.py baut daraus einen Testaufbau; im Browser lassen sich die
// Antworten über window.__info und localStorage "boot" umstellen, alle
// Aufrufe stehen in window.__mockCalls.

(() => {
  const listeners = {};
  const device = {
    path: "/dev/sde", vendor: "Intenso", model: "Jet Line", serial: "x", size: 62914560000,
    sector_size: 512, removable: true, bus: "Usb", mountpoints: [], is_system: false,
  };
  window.__info = {
    path: "/x/win11.iso", size: 9052962816,
    kind: { Iso: { volume_label: "CCCOMA_X64FRE_DE-DE_DV9", bootable: true, hybrid: null } },
  };
  const windowsBoot = {
    fileSystem: "ntfs", windows: true, requiresNtfs: true, uefi: true, biosUnsupported: null,
    revokedLoaders: [], persistence: null,
  };
  const emit = (name, payload) => (listeners[name] || []).forEach((handler) => handler({ payload }));
  let timer = null;
  window.__mockCalls = [];

  function simulateJob() {
    let done = 0;
    const total = 9437184;
    emit("write-progress", { phase: "preparing", done: 0, total: null });
    timer = setInterval(() => {
      done += total / 40;
      if (done >= total) {
        clearInterval(timer);
        emit("write-progress", { phase: "syncing", done: 0, total: null });
        setTimeout(() => emit("write-finished", { ok: true, cancelled: false, written: total, message: "" }), 300);
        return;
      }
      emit("write-progress", { phase: "writing", done, total });
    }, 100);
  }

  const commands = {
    user_name: () => "tester",
    initial_image: () => "/x/urbtest.iso",
    list_devices: () => [device],
    inspect_image: () => window.__info,
    iso_boot_support: () => JSON.parse(localStorage.getItem("boot") ?? "null") ?? windowsBoot,
    hash_image: () => [],
    cancel_write: () => {
      clearInterval(timer);
      emit("write-finished", { ok: false, cancelled: true, written: 0, message: "cancelled" });
    },
    start_write: simulateJob,
  };

  const currentWindow = {
    close() {}, minimize() {}, toggleMaximize() {},
    startResizeDragging: async (direction) => window.__mockCalls.push(["resize", direction]),
  };

  window.__TAURI__ = {
    core: {
      invoke: async (cmd, args) => {
        window.__mockCalls.push([cmd, args]);
        return commands[cmd] ? commands[cmd](args) : null;
      },
    },
    event: { listen: async (name, handler) => { (listeners[name] ||= []).push(handler); return () => {}; } },
    window: { getCurrentWindow: () => currentWindow },
    dialog: {
      open: async () => "/x/urbtest.iso",
      save: async (options) => { window.__saveOptions = options; return "/x/sicherung.vhd"; },
    },
  };
})();
