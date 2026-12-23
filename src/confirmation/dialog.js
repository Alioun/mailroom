ObjC.import("Cocoa");

function run() {
  const language = ObjC.unwrap($.NSLocale.preferredLanguages.objectAtIndex(0));
  const german = language.startsWith("de");
  const shown = german ? text.de : text.en;
  const app = $.NSApplication.sharedApplication;
  app.setActivationPolicy($.NSApplicationActivationPolicyAccessory);

  const alert = $.NSAlert.alloc.init;
  alert.icon = $.NSImage.imageNamed($.NSImageNameCaution);
  alert.messageText = shown.title;
  alert.informativeText = shown.detail;
  // The first button answers to Return.
  alert.addButtonWithTitle(german ? "Abbrechen" : "Cancel").keyEquivalent = "\r";
  alert.addButtonWithTitle(german ? "Freigeben" : "Approve");

  // A long batch scrolls, so every action can be read before the answer.
  const width = 440;
  const list = $.NSTextView.alloc.initWithFrame($.NSMakeRect(0, 0, width, 0));
  list.string = shown.actions.join("\n\n");
  list.font = $.NSFont.systemFontOfSize(13);
  list.editable = false;
  list.drawsBackground = false;
  list.textContainerInset = $.NSMakeSize(4, 6);
  list.sizeToFit;
  const height = Math.min(list.frame.size.height, 320);
  const scroll = $.NSScrollView.alloc.initWithFrame($.NSMakeRect(0, 0, width, height));
  scroll.hasVerticalScroller = true;
  scroll.borderType = $.NSBezelBorder;
  scroll.documentView = list;
  alert.accessoryView = scroll;

  app.activateIgnoringOtherApps(true);
  alert.window.level = $.NSModalPanelWindowLevel;
  return alert.runModal == $.NSAlertSecondButtonReturn ? "approved" : "cancelled";
}
