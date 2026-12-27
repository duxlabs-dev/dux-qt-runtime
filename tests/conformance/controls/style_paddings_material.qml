// The paddings and sizes a style gives: as they come, with a padding and a spacing, mirrored, and put back.
import QtQuick
import QtQuick.Controls.Material
Item { id: top; width: 600; height: 600
 Component { id: mirror; Item { parent: null; property Item of; Component.onCompleted: of.LayoutMirroring.enabled = true } }
 Component { id: cButton; Button { } }
 Component { id: cRoundButton; RoundButton { } }
 Component { id: cToolButton; ToolButton { } }
 Component { id: cDelayButton; DelayButton { } }
 Component { id: cCheckBox; CheckBox { } }
 Component { id: cRadioButton; RadioButton { } }
 Component { id: cSwitch; Switch { } }
 Component { id: cCheckDelegate; CheckDelegate { } }
 Component { id: cItemDelegate; ItemDelegate { } }
 Component { id: cRadioDelegate; RadioDelegate { } }
 Component { id: cSwitchDelegate; SwitchDelegate { } }
 Component { id: cSwipeDelegate; SwipeDelegate { } }
 Component { id: cTabButton; TabButton { } }
 Component { id: cMenuItem; MenuItem { } }
 Component { id: cMenuBarItem; MenuBarItem { } }
 Component { id: cComboBox; ComboBox { } }
 Component { id: cTextField; TextField { } }
 Component { id: cTextArea; TextArea { } }
 Component { id: cLabel; Label { } }
 Component { id: cSlider; Slider { } }
 Component { id: cRangeSlider; RangeSlider { } }
 Component { id: cDial; Dial { } }
 Component { id: cProgressBar; ProgressBar { } }
 Component { id: cBusyIndicator; BusyIndicator { } }
 Component { id: cTumbler; Tumbler { } }
 Component { id: cPageIndicator; PageIndicator { } }
 Component { id: cScrollBar; ScrollBar { } }
 Component { id: cScrollIndicator; ScrollIndicator { } }
 Component { id: cGroupBox; GroupBox { } }
 Component { id: cFrame; Frame { } }
 Component { id: cPane; Pane { } }
 Component { id: cPage; Page { } }
 Component { id: cToolBar; ToolBar { } }
 Component { id: cTabBar; TabBar { } }
 Component { id: cMenuBar; MenuBar { } }
 Component { id: cDialogButtonBox; DialogButtonBox { } }
 Component { id: cMenuSeparator; MenuSeparator { } }
 Component { id: cToolSeparator; ToolSeparator { } }
 Component { id: cPopup; Popup { } }
 Component { id: cDialog; Dialog { } }
 Component { id: cMenu; Menu { } }
 Component { id: cToolTip; ToolTip { } }
 Component { id: cDrawer; Drawer { } }
 Component { id: cFlat; Button { flat: true; text: "ab" } }
 Component { id: cTitled; GroupBox { title: "ab" } }
 Component { id: cCheckable; MenuItem { text: "ab"; checkable: true } }
 Component { id: cFlatCombo; ComboBox { flat: true; model: ["a"] } }
 Component { id: cHorizontal; ToolSeparator { orientation: Qt.Horizontal } }
 Component { id: cBig; DelayButton { text: "ab" } }
 function show(n, how, o) { console.log(n, how, ["padding", "horizontalPadding", "verticalPadding", "leftPadding", "rightPadding", "topPadding", "bottomPadding", "spacing"].filter(k => k in o).map(k => k[0] + ":" + o[k]).join(" "), o.implicitWidth + "x" + o.implicitHeight) }
 property font font: Qt.font({ family: "Google Sans Flex", pixelSize: 14 })
 function t(n, c) {
  let o = c.createObject(top, { font }); show(n, "plain", o)
  if (!("padding" in o)) return; o.padding = 20; show(n, "20", o); if ("spacing" in o) o.spacing = 11; show(n, "spacing", o); if (o instanceof Item) { mirror.createObject(top, { of: o }) } show(n, "mirrored", o); o.padding = undefined; show(n, "reset", o)
  o.destroy()
  o = c.createObject(top, { font, padding: 3 }); show(n, "3", o); o.destroy() }
 Component.onCompleted: {
  t("Button", cButton)
  t("RoundButton", cRoundButton)
  t("ToolButton", cToolButton)
  t("DelayButton", cDelayButton)
  t("CheckBox", cCheckBox)
  t("RadioButton", cRadioButton)
  t("Switch", cSwitch)
  t("CheckDelegate", cCheckDelegate)
  t("ItemDelegate", cItemDelegate)
  t("RadioDelegate", cRadioDelegate)
  t("SwitchDelegate", cSwitchDelegate)
  t("SwipeDelegate", cSwipeDelegate)
  t("TabButton", cTabButton)
  t("MenuItem", cMenuItem)
  t("MenuBarItem", cMenuBarItem)
  t("ComboBox", cComboBox)
  t("TextField", cTextField)
  t("TextArea", cTextArea)
  t("Label", cLabel)
  t("Slider", cSlider)
  t("RangeSlider", cRangeSlider)
  t("Dial", cDial)
  t("ProgressBar", cProgressBar)
  t("BusyIndicator", cBusyIndicator)
  t("Tumbler", cTumbler)
  t("PageIndicator", cPageIndicator)
  t("ScrollBar", cScrollBar)
  t("ScrollIndicator", cScrollIndicator)
  t("GroupBox", cGroupBox)
  t("Frame", cFrame)
  t("Pane", cPane)
  t("Page", cPage)
  t("ToolBar", cToolBar)
  t("TabBar", cTabBar)
  t("MenuBar", cMenuBar)
  t("DialogButtonBox", cDialogButtonBox)
  t("MenuSeparator", cMenuSeparator)
  t("ToolSeparator", cToolSeparator)
  for (const [n, c] of [["Flat", cFlat], ["Titled", cTitled], ["Checkable", cCheckable], ["FlatCombo", cFlatCombo], ["Horizontal", cHorizontal], ["Big", cBig]]) t(n, c)
  t("Popup", cPopup)
  t("Dialog", cDialog)
  t("Menu", cMenu)
  t("ToolTip", cToolTip)
  t("Drawer", cDrawer)
  Qt.quit() }
}
