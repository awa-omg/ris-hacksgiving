package ui

import (
	"strings"

	"github.com/charmbracelet/bubbles/cursor"
	"github.com/charmbracelet/bubbles/textinput"
	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

const (
	chatLabelWidth = 5
	chatInputPad   = 4
	minInputSize   = 10
	chatEmptyText  = "No messages yet. Write a question and press enter."
	chatBusyText   = "ris is replying…"
	chatNoText     = "The agent returned no text."
	chatBusyNotice = "Wait for the previous reply before sending another message."
	chatEmptyInput = "Write a message before pressing enter."
)

type chatEntry struct {
	role    string
	text    string
	actions []api.ChatAction
}

type chatTab struct {
	client  *api.Client
	input   textinput.Model
	entries []chatEntry
	mode    string
	sending bool
}

func newChatTab(client *api.Client) chatTab {
	input := textinput.New()
	input.Prompt = "> "
	input.Placeholder = "Write a message and press enter"
	input.CharLimit = 2000
	input.Cursor.SetMode(cursor.CursorStatic)
	return chatTab{client: client, input: input}
}

func (t *chatTab) Focus(on bool) {
	if on {
		t.input.Focus()
	} else {
		t.input.Blur()
	}
}

func (t *chatTab) Resize(width int) {
	t.input.Width = max(width-chatInputPad, minInputSize)
}

func (t *chatTab) Key(msg tea.KeyMsg, fx *effects) tea.Cmd {
	if msg.String() == "enter" {
		return t.send(fx)
	}
	var cmd tea.Cmd
	t.input, cmd = t.input.Update(msg)
	return cmd
}

func (t *chatTab) send(fx *effects) tea.Cmd {
	if t.sending {
		fx.notice = newNotice(chatBusyNotice, levelInfo)
		return nil
	}
	text := strings.TrimSpace(t.input.Value())
	if text == "" {
		fx.notice = newNotice(chatEmptyInput, levelInfo)
		return nil
	}
	t.entries = append(t.entries, chatEntry{role: "You", text: text})
	t.sending = true
	t.input.Reset()
	fx.notice = &notice{}
	return postChat(t.client, text)
}

func (t *chatTab) Update(msg tea.Msg, fx *effects) tea.Cmd {
	m, ok := msg.(chatMsg)
	if !ok {
		return nil
	}
	t.sending = false
	if m.err != nil {
		if n := len(t.entries); n > 0 {
			t.entries = t.entries[:n-1]
		}
		if t.input.Value() == "" {
			t.input.SetValue(m.sent)
		}
		n := errorNotice(m.err)
		fx.notice = &n
		return nil
	}
	t.mode = m.value.Mode
	reply := strings.TrimSpace(m.value.Reply)
	if reply == "" {
		reply = chatNoText
	}
	t.entries = append(t.entries, chatEntry{role: "ris", text: reply, actions: m.value.Actions})
	fx.notice = &notice{}
	return nil
}

func (t chatTab) View(theme style.Theme, width, rows int) []string {
	var body []string
	if t.mode != "" {
		body = append(body, theme.Muted("Model mode: "+t.mode+"."), "")
	}
	if len(t.entries) == 0 {
		body = append(body, theme.Muted(format.Truncate(chatEmptyText, width)))
	}
	for _, e := range t.entries {
		body = append(body, renderEntry(theme, e, width)...)
		body = append(body, "")
	}
	if t.sending {
		body = append(body, theme.Muted(chatBusyText))
	}
	visible := max(rows-1, 1)
	if len(body) > visible {
		body = body[len(body)-visible:]
	}
	return append(body, t.input.View())
}

func renderEntry(theme style.Theme, e chatEntry, width int) []string {
	textWidth := max(width-chatLabelWidth, 10)
	var lines []string
	for i, line := range format.Wrap(e.text, textWidth) {
		label := strings.Repeat(" ", chatLabelWidth)
		if i == 0 {
			label = theme.Strong(format.Pad(e.role, chatLabelWidth))
		}
		lines = append(lines, label+line)
	}
	for _, action := range e.actions {
		lines = append(lines, strings.Repeat(" ", chatLabelWidth)+theme.Muted(format.Truncate(format.ActionLine(action), textWidth)))
	}
	return lines
}
