# The demo in the README. A real run of `heldbox check codex-cli`, recorded
# with vhs (https://github.com/charmbracelet/vhs). The two minutes spent
# waiting for the DNS log are cut; everything shown is real output.
Output docs/assets/demo.gif

Set Shell "bash"
Set FontSize 15
Set Width 1200
Set Height 580
Set Padding 24
Set Theme "Catppuccin Mocha"
Set WindowBar Colorful
Set TypingSpeed 60ms

Hide
Type `export PATH="$PWD/target/debug:$PATH" PS1='$ ' && clear`
Enter
Show

Sleep 800ms
Type "heldbox check codex-cli"
Sleep 600ms
Enter
Sleep 6s
Hide
Sleep 22s
Show
Sleep 3s
Hide
Sleep 140s
Show
Sleep 14s
