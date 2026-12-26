//! The names of keys in key sequences, and the bindings of the standard keys.
//!
//! They are what Qt 6.12 gives on Linux, and the bindings on macOS what it gives in a window there.

/// Keys that aren't a character, with their portable names.
pub const NAMES: &[(u32, &str)] = &[
    (0x0000_0020, "Space"),
    (0x0100_0000, "Esc"),
    (0x0100_0001, "Tab"),
    (0x0100_0002, "Backtab"),
    (0x0100_0003, "Backspace"),
    (0x0100_0004, "Return"),
    (0x0100_0005, "Enter"),
    (0x0100_0006, "Ins"),
    (0x0100_0007, "Del"),
    (0x0100_0008, "Pause"),
    (0x0100_0009, "Print"),
    (0x0100_000a, "SysReq"),
    (0x0100_000b, "Clear"),
    (0x0100_0010, "Home"),
    (0x0100_0011, "End"),
    (0x0100_0012, "Left"),
    (0x0100_0013, "Up"),
    (0x0100_0014, "Right"),
    (0x0100_0015, "Down"),
    (0x0100_0016, "PgUp"),
    (0x0100_0017, "PgDown"),
    (0x0100_0020, "Shift"),
    (0x0100_0021, "Control"),
    (0x0100_0022, "Meta"),
    (0x0100_0023, "Alt"),
    (0x0100_0024, "CapsLock"),
    (0x0100_0025, "NumLock"),
    (0x0100_0026, "ScrollLock"),
    (0x0100_0030, "F1"),
    (0x0100_0031, "F2"),
    (0x0100_0032, "F3"),
    (0x0100_0033, "F4"),
    (0x0100_0034, "F5"),
    (0x0100_0035, "F6"),
    (0x0100_0036, "F7"),
    (0x0100_0037, "F8"),
    (0x0100_0038, "F9"),
    (0x0100_0039, "F10"),
    (0x0100_003a, "F11"),
    (0x0100_003b, "F12"),
    (0x0100_003c, "F13"),
    (0x0100_003d, "F14"),
    (0x0100_003e, "F15"),
    (0x0100_003f, "F16"),
    (0x0100_0040, "F17"),
    (0x0100_0041, "F18"),
    (0x0100_0042, "F19"),
    (0x0100_0043, "F20"),
    (0x0100_0044, "F21"),
    (0x0100_0045, "F22"),
    (0x0100_0046, "F23"),
    (0x0100_0047, "F24"),
    (0x0100_0048, "F25"),
    (0x0100_0049, "F26"),
    (0x0100_004a, "F27"),
    (0x0100_004b, "F28"),
    (0x0100_004c, "F29"),
    (0x0100_004d, "F30"),
    (0x0100_004e, "F31"),
    (0x0100_004f, "F32"),
    (0x0100_0050, "F33"),
    (0x0100_0051, "F34"),
    (0x0100_0052, "F35"),
    (0x0100_0055, "Menu"),
    (0x0100_0058, "Help"),
    (0x0100_1137, "Code input"),
    (0x0100_113d, "Multiple Candidate"),
    (0x0100_113e, "Previous Candidate"),
    (0x0100_1121, "Kanji"),
    (0x0100_1122, "Muhenkan"),
    (0x0100_1123, "Henkan"),
    (0x0100_1124, "Romaji"),
    (0x0100_1125, "Hiragana"),
    (0x0100_1126, "Katakana"),
    (0x0100_1127, "Hiragana Katakana"),
    (0x0100_1128, "Zenkaku"),
    (0x0100_1129, "Hankaku"),
    (0x0100_112a, "Zenkaku Hankaku"),
    (0x0100_112b, "Touroku"),
    (0x0100_112c, "Massyo"),
    (0x0100_112d, "Kana Lock"),
    (0x0100_112e, "Kana Shift"),
    (0x0100_112f, "Eisu Shift"),
    (0x0100_1130, "Eisu toggle"),
    (0x0100_1131, "Hangul"),
    (0x0100_1132, "Hangul Start"),
    (0x0100_1133, "Hangul End"),
    (0x0100_1134, "Hangul Hanja"),
    (0x0100_1135, "Hangul Jamo"),
    (0x0100_1136, "Hangul Romaja"),
    (0x0100_1138, "Hangul Jeonja"),
    (0x0100_1139, "Hangul Banja"),
    (0x0100_113a, "Hangul PreHanja"),
    (0x0100_113b, "Hangul PostHanja"),
    (0x0100_113f, "Hangul Special"),
    (0x0100_0061, "Back"),
    (0x0100_0062, "Forward"),
    (0x0100_0063, "Stop"),
    (0x0100_0064, "Refresh"),
    (0x0100_0070, "Volume Down"),
    (0x0100_0071, "Volume Mute"),
    (0x0100_0072, "Volume Up"),
    (0x0100_0073, "Bass Boost"),
    (0x0100_0074, "Bass Up"),
    (0x0100_0075, "Bass Down"),
    (0x0100_0076, "Treble Up"),
    (0x0100_0077, "Treble Down"),
    (0x0100_0080, "Media Play"),
    (0x0100_0081, "Media Stop"),
    (0x0100_0082, "Media Previous"),
    (0x0100_0083, "Media Next"),
    (0x0100_0084, "Media Record"),
    (0x0100_0085, "Media Pause"),
    (0x0100_0086, "Toggle Media Play/Pause"),
    (0x0100_0090, "Home Page"),
    (0x0100_0091, "Favorites"),
    (0x0100_0092, "Search"),
    (0x0100_0093, "Standby"),
    (0x0100_0094, "Open URL"),
    (0x0100_00a0, "Launch Mail"),
    (0x0100_00a1, "Launch Media"),
    (0x0100_00a2, "Launch (0)"),
    (0x0100_00a3, "Launch (1)"),
    (0x0100_00a4, "Launch (2)"),
    (0x0100_00a5, "Launch (3)"),
    (0x0100_00a6, "Launch (4)"),
    (0x0100_00a7, "Launch (5)"),
    (0x0100_00a8, "Launch (6)"),
    (0x0100_00a9, "Launch (7)"),
    (0x0100_00aa, "Launch (8)"),
    (0x0100_00ab, "Launch (9)"),
    (0x0100_00ac, "Launch (A)"),
    (0x0100_00ad, "Launch (B)"),
    (0x0100_00ae, "Launch (C)"),
    (0x0100_00af, "Launch (D)"),
    (0x0100_00b0, "Launch (E)"),
    (0x0100_00b1, "Launch (F)"),
    (0x0100_00b2, "Monitor Brightness Up"),
    (0x0100_00b3, "Monitor Brightness Down"),
    (0x0100_00b4, "Keyboard Light On/Off"),
    (0x0100_00b5, "Keyboard Brightness Up"),
    (0x0100_00b6, "Keyboard Brightness Down"),
    (0x0100_00b7, "Power Off"),
    (0x0100_00b8, "Wake Up"),
    (0x0100_00b9, "Eject"),
    (0x0100_00ba, "Screensaver"),
    (0x0100_00bb, "WWW"),
    (0x0100_00bc, "Memo"),
    (0x0100_00bd, "LightBulb"),
    (0x0100_00be, "Shop"),
    (0x0100_00bf, "History"),
    (0x0100_00c0, "Add Favorite"),
    (0x0100_00c1, "Hot Links"),
    (0x0100_00c2, "Adjust Brightness"),
    (0x0100_00c3, "Finance"),
    (0x0100_00c4, "Community"),
    (0x0100_00c5, "Media Rewind"),
    (0x0100_00c6, "Back Forward"),
    (0x0100_00c7, "Application Left"),
    (0x0100_00c8, "Application Right"),
    (0x0100_00c9, "Book"),
    (0x0100_00ca, "CD"),
    (0x0100_00cb, "Calculator"),
    (0x0100_00cc, "To-do list"),
    (0x0100_00cd, "Clear Grab"),
    (0x0100_00ce, "Close"),
    (0x0100_00cf, "Copy"),
    (0x0100_00d0, "Cut"),
    (0x0100_00d1, "Display"),
    (0x0100_00d2, "DOS"),
    (0x0100_00d3, "Documents"),
    (0x0100_00d4, "Spreadsheet"),
    (0x0100_00d5, "Browser"),
    (0x0100_00d6, "Game"),
    (0x0100_00d7, "Go"),
    (0x0100_00d8, "iTouch"),
    (0x0100_00d9, "Logoff"),
    (0x0100_00da, "Market"),
    (0x0100_00db, "Meeting"),
    (0x0100_00dc, "Keyboard Menu"),
    (0x0100_00dd, "Menu PB"),
    (0x0100_00de, "My Sites"),
    (0x0100_00df, "News"),
    (0x0100_00e0, "Home Office"),
    (0x0100_00e1, "Option"),
    (0x0100_00e2, "Paste"),
    (0x0100_00e3, "Phone"),
    (0x0100_00e4, "Calendar"),
    (0x0100_00e5, "Reply"),
    (0x0100_00e6, "Reload"),
    (0x0100_00e7, "Rotate Windows"),
    (0x0100_00e8, "Rotation PB"),
    (0x0100_00e9, "Rotation KB"),
    (0x0100_00ea, "Save"),
    (0x0100_00eb, "Send"),
    (0x0100_00ec, "Spellchecker"),
    (0x0100_00ed, "Split Screen"),
    (0x0100_00ee, "Support"),
    (0x0100_00ef, "Task Panel"),
    (0x0100_00f0, "Terminal"),
    (0x0100_00f1, "Tools"),
    (0x0100_00f2, "Travel"),
    (0x0100_00f3, "Video"),
    (0x0100_00f4, "Word Processor"),
    (0x0100_00f5, "XFer"),
    (0x0100_00f6, "Zoom In"),
    (0x0100_00f7, "Zoom Out"),
    (0x0100_00f8, "Away"),
    (0x0100_00f9, "Messenger"),
    (0x0100_00fa, "WebCam"),
    (0x0100_00fb, "Mail Forward"),
    (0x0100_00fc, "Pictures"),
    (0x0100_00fd, "Music"),
    (0x0100_00fe, "Battery"),
    (0x0100_00ff, "Bluetooth"),
    (0x0100_0100, "Wireless"),
    (0x0100_0101, "Ultra Wide Band"),
    (0x0100_0102, "Media Fast Forward"),
    (0x0100_0103, "Audio Repeat"),
    (0x0100_0104, "Audio Random Play"),
    (0x0100_0105, "Subtitle"),
    (0x0100_0106, "Audio Cycle Track"),
    (0x0100_0107, "Time"),
    (0x0100_0108, "Hibernate"),
    (0x0100_0109, "View"),
    (0x0100_010a, "Top Menu"),
    (0x0100_010b, "Power Down"),
    (0x0100_010c, "Suspend"),
    (0x0100_010d, "Adjust contrast"),
    (0x0100_010e, "Launch (G)"),
    (0x0100_010f, "Launch (H)"),
    (0x0100_0110, "Touchpad Toggle"),
    (0x0100_0111, "Touchpad On"),
    (0x0100_0112, "Touchpad Off"),
    (0x0100_0113, "Microphone Mute"),
    (0x0100_0114, "Red"),
    (0x0100_0115, "Green"),
    (0x0100_0116, "Yellow"),
    (0x0100_0117, "Blue"),
    (0x0100_0118, "Channel Up"),
    (0x0100_0119, "Channel Down"),
    (0x0100_011a, "Guide"),
    (0x0100_011b, "Info"),
    (0x0100_011c, "Settings"),
    (0x0100_011d, "Microphone Volume Up"),
    (0x0100_011e, "Microphone Volume Down"),
    (0x0100_011f, "Keyboard"),
    (0x0100_0120, "New"),
    (0x0100_0121, "Open"),
    (0x0100_0122, "Find"),
    (0x0100_0123, "Undo"),
    (0x0100_0124, "Redo"),
    (0x0101_0000, "Select"),
    (0x0101_0001, "Yes"),
    (0x0101_0002, "No"),
    (0x0102_0001, "Cancel"),
    (0x0102_0002, "Printer"),
    (0x0102_0003, "Execute"),
    (0x0102_0004, "Sleep"),
    (0x0102_0005, "Play"),
    (0x0102_0006, "Zoom"),
    (0x0102_000a, "Exit"),
    (0x0110_0000, "Context1"),
    (0x0110_0001, "Context2"),
    (0x0110_0002, "Context3"),
    (0x0110_0003, "Context4"),
    (0x0110_0004, "Call"),
    (0x0110_0005, "Hangup"),
    (0x0110_0006, "Flip"),
    (0x0110_0007, "Toggle Call/Hangup"),
    (0x0110_0008, "Voice Dial"),
    (0x0110_0009, "Last Number Redial"),
    (0x0110_0020, "Camera Shutter"),
    (0x0110_0021, "Camera Focus"),
];

/// What native text calls some of them on macOS.
pub const MAC_NAMES: &[(u32, &str)] = &[
    (0x0100_0000, "⎋"),
    (0x0100_0001, "⇥"),
    (0x0100_0002, "⇤"),
    (0x0100_0003, "⌫"),
    (0x0100_0004, "↵"),
    (0x0100_0005, "⌤"),
    (0x0100_0007, "⌦"),
    (0x0100_000b, "⌧"),
    (0x0100_0010, "↖"),
    (0x0100_0011, "↘"),
    (0x0100_0012, "←"),
    (0x0100_0013, "↑"),
    (0x0100_0014, "→"),
    (0x0100_0015, "↓"),
    (0x0100_0016, "⇞"),
    (0x0100_0017, "⇟"),
    (0x0100_0020, "⇧"),
    (0x0100_0021, "⌘"),
    (0x0100_0022, "⌃"),
    (0x0100_0023, "⌥"),
    (0x0100_0024, "⇪"),
    (0x0100_00b9, "⏏"),
];

/// Other spellings that are read too.
pub const ALIASES: &[(&str, u32)] = &[
    ("Escape", 0x0100_0000),
    ("Insert", 0x0100_0006),
    ("Delete", 0x0100_0007),
    ("Page Up", 0x0100_0016),
    ("Page Down", 0x0100_0017),
    ("Caps Lock", 0x0100_0024),
    ("Num Lock", 0x0100_0025),
    ("Scroll Lock", 0x0100_0026),
    ("Number Lock", 0x0100_0025),
    ("System Request", 0x0100_000a),
    ("Print Screen", 0x0100_0009),
];

/// `StandardKey` by number: its bindings on Windows, which Qt also has without a platform theme, and those on macOS.
pub const STANDARD: &[(&str, &str)] = &[
    ("", ""),                                                                                    // UnknownKey
    ("F1; Help", "Ctrl+?; Help"),                                                                // HelpContents
    ("Shift+F1", "Shift+F1"),                                                                    // WhatsThis
    ("Ctrl+O; Open", "Ctrl+O; Open"),                                                            // Open
    ("Ctrl+F4; Ctrl+W; Close", "Ctrl+W; Ctrl+F4; Close"),                                        // Close
    ("Ctrl+S; Save", "Ctrl+S; Save"),                                                            // Save
    ("Ctrl+N; New", "Ctrl+N; New"),                                                              // New
    ("Del", "Del; Meta+D"),                                                                      // Delete
    ("Ctrl+X; Shift+Del; Cut", "Ctrl+X; Meta+K; Cut"),                                           // Cut
    ("Ctrl+C; Ctrl+Ins; Copy", "Ctrl+C; Copy"),                                                  // Copy
    ("Ctrl+V; Shift+Ins; Paste", "Ctrl+V; Meta+Y; Paste"),                                       // Paste
    ("Ctrl+Z; Alt+Backspace; Undo", "Ctrl+Z; Undo"),                                             // Undo
    ("Ctrl+Y; Alt+Shift+Backspace; Ctrl+Shift+Z; Redo", "Ctrl+Shift+Z; Redo"),                   // Redo
    ("Alt+Left; Backspace; Back", "Ctrl+[; Ctrl+Left; Back"),                                    // Back
    ("Alt+Right; Shift+Backspace; Forward", "Ctrl+]; Ctrl+Right; Forward"),                      // Forward
    ("F5; Refresh", "Ctrl+R; Refresh"),                                                          // Refresh
    ("Ctrl++; Zoom In", "Ctrl++; Zoom In"),                                                      // ZoomIn
    ("Ctrl+-; Zoom Out", "Ctrl+-; Zoom Out"),                                                    // ZoomOut
    ("Ctrl+P", "Ctrl+P"),                                                                        // Print
    ("Ctrl+T", "Ctrl+T"),                                                                        // AddTab
    ("Ctrl+Tab; Ctrl+F6; Forward", "Ctrl+}; Ctrl+Tab; Forward"),                                 // NextChild
    ("Ctrl+Shift+Backtab; Ctrl+Shift+F6; Back", "Ctrl+{; Ctrl+Shift+Backtab; Back"),             // PreviousChild
    ("Ctrl+F; Find", "Ctrl+F; Find"),                                                            // Find
    ("F3; Ctrl+G", "Ctrl+G"),                                                                    // FindNext
    ("Shift+F3; Ctrl+Shift+G", "Ctrl+Shift+G"),                                                  // FindPrevious
    ("Ctrl+H", ""),                                                                              // Replace
    ("Ctrl+A", "Ctrl+A"),                                                                        // SelectAll
    ("Ctrl+B", "Ctrl+B"),                                                                        // Bold
    ("Ctrl+I", "Ctrl+I"),                                                                        // Italic
    ("Ctrl+U", "Ctrl+U"),                                                                        // Underline
    ("Right", "Right; Meta+F"),                                                                  // MoveToNextChar
    ("Left", "Left; Meta+B"),                                                                    // MoveToPreviousChar
    ("Ctrl+Right", "Alt+Right"),                                                                 // MoveToNextWord
    ("Ctrl+Left", "Alt+Left"),                                                                   // MoveToPreviousWord
    ("Down", "Down; Meta+N"),                                                                    // MoveToNextLine
    ("Up", "Up; Meta+P"),                                                                        // MoveToPreviousLine
    ("PgDown", "PgDown; Meta+PgDown; Meta+Down; Meta+V; Alt+PgDown"),                            // MoveToNextPage
    ("PgUp", "PgUp; Meta+PgUp; Meta+Up; Alt+PgUp"),                                              // MoveToPreviousPage
    ("Home", "Meta+Left; Ctrl+Left"),                                                            // MoveToStartOfLine
    ("End", "Meta+Right; Ctrl+Right"),                                                           // MoveToEndOfLine
    ("", "Alt+Up; Meta+A"),                                                                      // MoveToStartOfBlock
    ("", "Alt+Down; Meta+E"),                                                                    // MoveToEndOfBlock
    ("Ctrl+Home", "Ctrl+Up; Home"),                      // MoveToStartOfDocument
    ("Ctrl+End", "Ctrl+Down; End"),                      // MoveToEndOfDocument
    ("Shift+Right", "Shift+Right"),                      // SelectNextChar
    ("Shift+Left", "Shift+Left"),                        // SelectPreviousChar
    ("Ctrl+Shift+Right", "Alt+Shift+Right"),             // SelectNextWord
    ("Ctrl+Shift+Left", "Alt+Shift+Left"),               // SelectPreviousWord
    ("Shift+Down", "Shift+Down"),                        // SelectNextLine
    ("Shift+Up", "Shift+Up"),                            // SelectPreviousLine
    ("Shift+PgDown", "Shift+PgDown"),                    // SelectNextPage
    ("Shift+PgUp", "Shift+PgUp"),                        // SelectPreviousPage
    ("Shift+Home", "Ctrl+Shift+Left; Meta+Shift+Left"),  // SelectStartOfLine
    ("Shift+End", "Ctrl+Shift+Right; Meta+Shift+Right"), // SelectEndOfLine
    ("", "Alt+Shift+Up; Meta+Shift+A"),                  // SelectStartOfBlock
    ("", "Alt+Shift+Down; Meta+Shift+E"),                // SelectEndOfBlock
    ("Ctrl+Shift+Home", "Ctrl+Shift+Up; Shift+Home"),    // SelectStartOfDocument
    ("Ctrl+Shift+End", "Ctrl+Shift+Down; Shift+End"),    // SelectEndOfDocument
    ("Ctrl+Backspace", "Alt+Backspace"),                 // DeleteStartOfWord
    ("Ctrl+Del", "Alt+Del"),                             // DeleteEndOfWord
    ("", ""),                                            // DeleteEndOfLine
    ("Enter; Return", "Enter; Return"),                  // InsertParagraphSeparator
    ("Shift+Enter; Shift+Return", "Meta+Enter; Meta+Return; Shift+Enter; Shift+Return; Meta+O"), // InsertLineSeparator
    ("Ctrl+Shift+S; Shift+Save", "Ctrl+Shift+S; Shift+Save"), // SaveAs
    ("", "Ctrl+,; Settings"),                            // Preferences
    ("", "Ctrl+Q; Exit"),                                // Quit
    ("F11; Alt+Enter", "Meta+Ctrl+F"),                   // FullScreen
    ("", ""),                                            // Deselect
    ("", ""),                                            // DeleteCompleteLine
    ("", "Backspace; Meta+H"),                           // Backspace
    ("Esc; Cancel", "Esc; Ctrl+.; Cancel"),              // Cancel
];

/// Where a Linux desktop has others than Windows.
pub const STANDARD_ON_LINUX: &[(usize, &str)] = &[
    (4, "Ctrl+W; Close"),                             // Close
    (7, "Del; Ctrl+D"),                               // Delete
    (10, "Ctrl+V; Shift+Ins; Ctrl+Shift+Ins; Paste"), // Paste
    (11, "Ctrl+Z; Undo"),                             // Undo
    (12, "Ctrl+Shift+Z; Redo"),                       // Redo
    (13, "Alt+Left; Back"),                           // Back
    (14, "Alt+Right; Forward"),                       // Forward
    (20, "Ctrl+Tab; Forward"),                        // NextChild
    (21, "Ctrl+Shift+Backtab; Back"),                 // PreviousChild
    (23, "F3"),                                       // FindNext
    (24, "Shift+F3"),                                 // FindPrevious
    (25, ""),                                         // Replace
    (39, "End; Ctrl+E"),                              // MoveToEndOfLine
    (60, "Ctrl+K"),                                   // DeleteEndOfLine
    (65, "Ctrl+Q"),                                   // Quit
    (66, ""),                                         // FullScreen
    (67, "Ctrl+Shift+A"),                             // Deselect
    (68, "Ctrl+U"),                                   // DeleteCompleteLine
];
