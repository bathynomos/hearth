import QtQuick
import QtQuick.Templates as T
import BathynomOS.Gnome

T.ApplicationWindow {
    color: Tokens.window
    palette.window: Tokens.window
    palette.windowText: Tokens.text
    palette.base: Tokens.view
    palette.text: Tokens.text
    palette.button: Tokens.window
    palette.buttonText: Tokens.text
    palette.highlight: Tokens.accent
    palette.accent: Tokens.accent
    palette.highlightedText: Tokens.accentText
    palette.placeholderText: Tokens.faded(Tokens.text, Tokens.disabled)
}
