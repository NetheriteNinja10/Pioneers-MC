package eula

import "testing"

func TestAcceptance(t *testing.T) {
	root := t.TempDir()
	if Accepted(root) {
		t.Fatal("fresh install must not be accepted")
	}
	if err := Accept(root); err != nil || !Accepted(root) {
		t.Fatalf("accept: %v", err)
	}
	// Changing the EULA text invalidates old acceptance.
	old := Text
	defer func() { Text = old }()
	Text += "\nnew clause"
	if Accepted(root) {
		t.Fatal("acceptance of an older EULA must not carry over")
	}
	Text = old
	if !Accepted(root) {
		t.Fatal("acceptance should be valid again for the original text")
	}
	if err := Revoke(root); err != nil || Accepted(root) {
		t.Fatalf("revoke: %v", err)
	}
	if Revoke(root) != nil {
		t.Fatal("revoking twice must be fine")
	}
}

func TestTextIsPlaceholder(t *testing.T) {
	if len(Text) == 0 {
		t.Fatal("EULA text is empty")
	}
}
