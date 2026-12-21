// Unit tests for the privacy check's patterns (tools/privacy-patterns.mjs). Run with: npm run test:ui
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  CONTROLLER_DETAILS,
  CONTROLLER_SEND,
  HID_SEIZE,
  LINUX_ACTIVE,
  LINUX_DEVICES,
  LOG,
  MAC_ACTIVE,
  MOUSE_MOVEMENT_CODES,
  NET,
  POINTER_POSITION,
  UI_SOCKET,
  WRITE,
  joinSplitPaths,
  withoutTestModules,
} from '../../tools/privacy-patterns.mjs';

test('network code is caught, including the ways the outside review found missing', () => {
  for (const line of [
    'let s = TcpStream::connect(addr)?;',
    'let socket = tokio::net::TcpSocket::new_v4()?;',
    'UdpSocket::bind("0.0.0.0:0")',
    'let c = reqwest::Client::new();',
    'UnixStream::connect(path)',
  ]) {
    assert.match(line, NET, line);
  }
  assert.doesNotMatch('let listener = TcpListener::bind(addr)', NET); // listening has its own rule
});

test('a WebSocket client in Rust is network code too (the server only accepts)', () => {
  for (const line of [
    'let (socket, _) = tokio_tungstenite::connect_async("ws://127.0.0.1:4455").await?;',
    'tokio_tungstenite::client_async(request, stream)',
    'let (socket, _) = tungstenite::connect(url)?;',
    'let (socket, _) = tungstenite::client::connect(url)?;',
  ]) {
    assert.match(line, NET, line);
  }
  assert.doesNotMatch('let ws = tokio_tungstenite::accept_async(stream).await?;', NET);
});

test('the UI may open a WebSocket to its own server only', () => {
  assert.doesNotMatch('const address = `ws://${location.host}/ws`;', UI_SOCKET);
  for (const line of [
    "new WebSocket('ws://127.0.0.1:4455')",
    'new WebSocket("wss://example.com/feed")',
    'const obs = `ws://localhost:${port}`;',
  ]) {
    assert.match(line, UI_SOCKET, line);
  }
});

test('file writes are caught, including File::options and write_all', () => {
  for (const line of [
    'std::fs::write(path, data)',
    'File::options().append(true).open(p)',
    'OpenOptions::new().write(true)',
    'file.write_all(bytes)?;',
    'tokio::fs::write(p, b).await',
    'fs::create_dir_all(dir)',
  ]) {
    assert.match(line, WRITE, line);
  }
  assert.doesNotMatch('let text = fs::read_to_string(p)?;', WRITE);
});

test('logging is caught', () => {
  for (const line of ['println!("{key}")', 'log::info!("x")', 'tracing::debug!(k)', 'dbg!(event)']) {
    assert.match(line, LOG, line);
  }
});

test('a path split over two lines is joined before checking', () => {
  assert.match(joinSplitPaths('std::fs\n    ::write(p, d)'), WRITE);
  assert.match(joinSplitPaths('tokio::net::\n    TcpSocket::new_v4()'), NET);
});

test('only test modules are skipped: code after them is still checked', () => {
  const source = [
    'fn real() {}',
    '#[cfg(test)]',
    'mod tests {',
    '    fn helper() { let _ = std::fs::write("t", "x"); if true { } }',
    '}',
    'fn after() { let _ = tokio::net::TcpSocket::new_v4(); }',
  ].join('\n');
  const checked = withoutTestModules(source);
  assert.doesNotMatch(checked, WRITE); // inside the test module: skipped
  assert.match(checked, NET); // after it: still checked
  assert.equal(checked.split('\n').length, source.split('\n').length); // line numbers unchanged
});

test('unbalanced braces: nothing is skipped', () => {
  const source = '#[cfg(test)]\nmod tests {\n fn t() { std::fs::write("a", "b"); \n';
  assert.equal(withoutTestModules(source), source);
});

test('macOS code that does more than listen is caught, in any spelling', () => {
  for (const line of [
    'CGEventTapOptions::Default,',
    'CGEventTapOptions :: Default,',
    'CGEventPost(tap, event);',
    'ev.post(CGEventTapLocation::HID);',
    'event.post_to_pid(pid);',
    'CGEventTapPostEvent(proxy, event);',
  ]) {
    assert.match(line, MAC_ACTIVE, line);
  }
});

test('the listen-only tap the app really uses is allowed', () => {
  for (const line of ['CGEventTapOptions::ListenOnly,', 'use core_graphics::event::{CGEventTap, CGEventTapOptions};']) {
    assert.doesNotMatch(line, MAC_ACTIVE, line);
  }
});

test('doing more than reading the keyboards on Linux is caught', () => {
  for (const line of [
    'keyboard.grab()?;',
    'let device = RawDevice::open(path)?;',
    'let device = VirtualDeviceBuilder::new()?',
    'std::fs::File::open("/dev/uinput")',
    'device.send_events(&events)',
  ]) {
    assert.match(line, LINUX_ACTIVE, line);
  }
});

test('the read-only Linux capture the app really uses is allowed', () => {
  for (const line of ['let Ok(events) = keyboard.fetch_events() else {', 'RawDevice::from_fd(file.into())']) {
    assert.doesNotMatch(line, LINUX_ACTIVE, line);
  }
  assert.match('use evdev::raw_stream::RawDevice;', LINUX_DEVICES);
});

test("asking where the pointer is or how it moves is caught, in every system's words", () => {
  for (const line of [
    'GetCursorPos(&mut point)?;',
    'let place = GetPhysicalCursorPos(&mut point);',
    'SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0)',
    'let data = &*(lparam.0 as *const MSLLHOOKSTRUCT);',
    'let dx = raw.data.mouse.lLastX;',
    'let dy = raw.data.mouse.lLastY;',
    'let at = event.location();',
    'let at = cg_event.location();',
    'let at = mouse_event . location ();',
    'let place = CGEventGetLocation(event);',
    'CGEventMaskBit(CGEventType::MouseMoved)',
    'CGEventMaskBit(CGEventType::LeftMouseDragged) | CGEventMaskBit(CGEventType::ScrollWheel)',
    'let kind = CGEventType::OtherMouseDragged;',
    'mask |= xinput::XIEventMask::RAW_MOTION;',
    'select_events(root, XI_RawMotion)',
    'let x = event.root_x;',
    'let y = event.root_y;',
    'let x = event.event_x;',
    'let y = event.event_y;',
  ]) {
    assert.match(line, POINTER_POSITION, line);
  }
});

test('the other ways to read the pointer are caught too', () => {
  for (const line of [
    'let pos = GetMessagePos();',
    'GetCursorInfo(&mut info)?;',
    'WM_MOUSEMOVE => track(lparam),',
    'let x = GET_X_LPARAM(lparam);',
    'XQueryPointer(display, root, &mut a, &mut b, &mut x, &mut y, &mut wx, &mut wy, &mut mask);',
    'MotionNotify => {}',
    'XI_Motion',
    'let p = NSEvent::mouseLocation();',
    'let p = event.locationInWindow();',
    'let dx = event.get_double_value_field(kCGMouseEventDeltaX);',
  ]) {
    assert.match(line, POINTER_POSITION, line);
  }
});

test('the mouse code the app really uses is allowed', () => {
  for (const line of [
    'let buttons = raw_input.data.mouse.Anonymous.Anonymous;',
    'handle_buttons(buttons.usButtonFlags, buttons.usButtonData);',
    '(BTN_LEFT, "MouseLeft"),',
    'RIDEV_INPUTSINK',
    'let mask = CGEventMaskBit(CGEventType::LeftMouseDown) | CGEventMaskBit(CGEventType::ScrollWheel);',
    'XI_RawButtonPress',
    'let location = info.location().map_or("an unknown place", |l| l.file());', // a panic report's source line
    'let location = settings_location();',
    'fn first_location() {}',
    'MouseLeft MouseRight MouseMiddle MouseBack MouseForward',
    'REL_WHEEL REL_HWHEEL',
  ]) {
    assert.doesNotMatch(line, POINTER_POSITION, line);
  }
});

test('the movement codes are caught but not the wheel codes next to them', () => {
  for (const line of ['REL_X', 'REL_Y', 'ABS_X', 'ABS_Y', 'let moved = code == REL_X || code == REL_Y;']) {
    assert.match(line, MOUSE_MOVEMENT_CODES, line);
  }
  for (const line of ['REL_WHEEL', 'REL_HWHEEL', 'REL_WHEEL_HI_RES', 'REL_XYZ', 'ABS_XTRA', 'BTN_LEFT']) {
    assert.doesNotMatch(line, MOUSE_MOVEMENT_CODES, line);
  }
});

test('sending anything to a game controller is caught, and reading one is not', () => {
  for (const line of [
    'XInputSetState(0, &mut vibration);',
    'let mut rumble = XINPUT_VIBRATION::default();',
    'ioctl(fd, EVIOCSFF, &effect);',
    'let effect = pad.device.upload_ff_effect(data)?;',
    'device.set_ff_gain(0xffff)?;',
    'controller.setPlayerIndex(GCControllerPlayerIndex::Index1);',
    'let engine = controller.haptics().unwrap().createEngineWithLocality(locality);',
    'if let Some(light) = unsafe { controller.light() } {',
    'motion.setSensorsActive(true);',
  ]) {
    assert.match(line, CONTROLLER_SEND, line);
  }
  for (const line of [
    'let result = unsafe { (self.get_state)(pad as u32, &mut reading) };',
    'GetProcAddress(library, s!("XInputGetState"))',
    'gamepad.setValueChangedHandler(RcBlock::as_ptr(&handler));',
    'home.setPreferredSystemGestureState(GCSystemGestureState::AlwaysReceive);',
    'let highlight = theme.highlight(key);',
  ]) {
    assert.doesNotMatch(line, CONTROLLER_SEND, line);
  }
});

test("reading a controller's name, battery or motion is caught, and its controls are not", () => {
  for (const line of [
    'let name = unsafe { controller.vendorName() };',
    'let kind = controller.productCategory();',
    'let level = controller.battery().map(|battery| battery.batteryLevel());',
    'let sensors = unsafe { controller.motion() };',
  ]) {
    assert.match(line, CONTROLLER_DETAILS, line);
  }
  for (const line of [
    'GcButton::Home => gamepad.buttonHome(),',
    'unsafe { (pad.xAxis().value(), pad.yAxis().value()) }',
    'let Some(gamepad) = (unsafe { controller.extendedGamepad() }) else {',
    'let promotion = settings.promotion();',
  ]) {
    assert.doesNotMatch(line, CONTROLLER_DETAILS, line);
  }
});

test("writing to a controller through macOS's HID is caught, and reading its controls is not", () => {
  for (const line of [
    'IOHIDDeviceSetReport(device, kIOHIDReportTypeOutput, 0, bytes, length);',
    'IOHIDDeviceSetReportWithCallback(device, kind, id, bytes, length, 1.0, callback, context);',
    'IOHIDDeviceSetValue(device, element, value);',
    'IOHIDDeviceSetValueMultiple(device, values);',
    'IOHIDDeviceSetProperty(device, key, value);',
    'IOHIDElementSetProperty(element, key, value);',
    'let transaction = IOHIDTransactionCreate(allocator, device, direction, 0);',
  ]) {
    assert.match(line, CONTROLLER_SEND, line);
  }
  for (const line of [
    'IOHIDDeviceRegisterInputValueCallback(device, Some(value_changed), context);',
    'IOHIDManagerSetDeviceMatchingMultiple(manager, matching.as_concrete_TypeRef());',
    'let value = IOHIDValueGetIntegerValue(value);',
  ]) {
    assert.doesNotMatch(line, CONTROLLER_SEND, line);
  }
});

test("reading a controller's name, maker, serial or battery through macOS's HID is caught, and its ids are not", () => {
  for (const line of [
    'let name = IOHIDDeviceGetProperty(device, kIOHIDProductKey);',
    'let maker = IOHIDDeviceGetProperty(device, kIOHIDManufacturerKey);',
    'let serial = IOHIDDeviceGetProperty(device, kIOHIDSerialNumberKey);',
    'const NAME_KEY: &str = "Product";',
    'let key = CFString::from_static_string("SerialNumber");',
    'let key = CFString::from_static_string("Manufacturer");',
    'let key = CFString::from_static_string("BatteryPercent");',
    'IOHIDDeviceGetReport(device, kIOHIDReportTypeFeature, 0, bytes, &mut length);',
  ]) {
    assert.match(line, CONTROLLER_DETAILS, line);
  }
  for (const line of [
    'const VENDOR_ID_KEY: &str = "VendorID";',
    'const PRODUCT_ID_KEY: &str = "ProductID";',
    'let vendor = IOHIDDeviceGetProperty(device, kIOHIDVendorIDKey);',
    'let product = IOHIDDeviceGetProperty(device, kIOHIDProductIDKey);',
  ]) {
    assert.doesNotMatch(line, CONTROLLER_DETAILS, line);
  }
});

test('a HID device opened any other way than shared is caught', () => {
  for (const line of [
    'let opened = unsafe { IOHIDManagerOpen(manager, kIOHIDOptionsTypeSeizeDevice) };',
    'let opened = unsafe { IOHIDManagerOpen(manager, 1) };',
    'let opened = unsafe { IOHIDManagerOpen(manager, 0) };',
    'IOHIDDeviceOpen(device, SEIZE);',
    'const OPEN_SHARED: u32 = 1;',
    'const OPEN_SHARED: IOOptionBits = 0x01;',
  ]) {
    assert.match(line, HID_SEIZE, line);
  }
  for (const line of [
    'let opened = unsafe { IOHIDManagerOpen(manager, OPEN_SHARED) };',
    'IOHIDManagerClose(manager, OPEN_SHARED);',
    'const OPEN_SHARED: u32 = 0;',
    '    fn IOHIDManagerOpen(manager: IOHIDManagerRef, options: u32) -> IOReturn;',
  ]) {
    assert.doesNotMatch(line, HID_SEIZE, line);
  }
});
