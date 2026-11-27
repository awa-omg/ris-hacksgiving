package api

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"
)

const RequestTimeout = 10 * time.Second
const ChatTimeout = 180 * time.Second

const maxResponseBytes = 8 << 20

type Client struct {
	base    string
	http    *http.Client
	timeout time.Duration
}

type runRequest struct {
	Rounds             int `json:"rounds"`
	CandidatesPerRound int `json:"candidates_per_round"`
}

type chatRequest struct {
	Message string `json:"message"`
}

func New(baseURL string) (*Client, error) {
	raw := strings.TrimSpace(baseURL)
	u, err := url.Parse(raw)
	if err != nil || (u.Scheme != "http" && u.Scheme != "https") || u.Host == "" {
		return nil, fmt.Errorf("RSI_URL %q is not a valid address; use something like http://127.0.0.1:8080", raw)
	}
	return &Client{
		base:    strings.TrimRight(u.String(), "/"),
		http:    &http.Client{},
		timeout: RequestTimeout,
	}, nil
}

func (c *Client) Health(ctx context.Context) (Health, error) {
	var out Health
	err := c.do(ctx, http.MethodGet, "/health", nil, &out)
	return out, err
}

func (c *Client) Dataset(ctx context.Context) (Dataset, error) {
	var out Dataset
	err := c.do(ctx, http.MethodGet, "/dataset", nil, &out)
	return out, err
}

func (c *Client) Versions(ctx context.Context) (VersionList, error) {
	var out VersionList
	err := c.do(ctx, http.MethodGet, "/versions", nil, &out)
	return out, err
}

func (c *Client) Version(ctx context.Context, id int) (VersionDetail, error) {
	var out VersionDetail
	err := c.do(ctx, http.MethodGet, "/versions/"+strconv.Itoa(id), nil, &out)
	return out, err
}

func (c *Client) Undo(ctx context.Context) (UndoResult, error) {
	var out UndoResult
	err := c.do(ctx, http.MethodPost, "/versions/undo", nil, &out)
	return out, err
}

func (c *Client) StartRun(ctx context.Context, rounds, candidates int) (RunCreated, error) {
	var out RunCreated
	err := c.do(ctx, http.MethodPost, "/runs", runRequest{Rounds: rounds, CandidatesPerRound: candidates}, &out)
	return out, err
}

func (c *Client) Runs(ctx context.Context) (RunList, error) {
	var out RunList
	err := c.do(ctx, http.MethodGet, "/runs", nil, &out)
	return out, err
}

func (c *Client) Run(ctx context.Context, id string) (Run, error) {
	var out Run
	err := c.do(ctx, http.MethodGet, "/runs/"+url.PathEscape(id), nil, &out)
	return out, err
}

func (c *Client) Audit(ctx context.Context, limit int) (AuditList, error) {
	var out AuditList
	err := c.do(ctx, http.MethodGet, "/audit?limit="+strconv.Itoa(limit), nil, &out)
	return out, err
}

func (c *Client) VerifyAudit(ctx context.Context) (AuditVerify, error) {
	var out AuditVerify
	err := c.do(ctx, http.MethodGet, "/audit/verify", nil, &out)
	return out, err
}

func (c *Client) Chat(parent context.Context, message string) (ChatReply, error) {
	ctx, cancel := context.WithTimeout(parent, ChatTimeout)
	defer cancel()
	payload, err := json.Marshal(chatRequest{Message: message})
	if err != nil {
		return ChatReply{}, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.base+"/api/chat/stream", bytes.NewReader(payload))
	if err != nil {
		return ChatReply{}, err
	}
	req.Header.Set("Accept", "text/event-stream")
	req.Header.Set("Content-Type", "application/json")
	resp, err := (&http.Client{}).Do(req)
	if err != nil {
		if parent.Err() != nil {
			return ChatReply{}, parent.Err()
		}
		if errors.Is(ctx.Err(), context.DeadlineExceeded) {
			return ChatReply{}, &Error{
				Code:    CodeUnavailable,
				Message: fmt.Sprintf("no response from %s after %s", c.base, ChatTimeout),
			}
		}
		return ChatReply{}, c.transportError(parent, ctx, err)
	}
	defer resp.Body.Close()
	if resp.StatusCode >= http.StatusMultipleChoices {
		data, _ := io.ReadAll(io.LimitReader(resp.Body, maxResponseBytes))
		return ChatReply{}, parseError(resp.StatusCode, data)
	}

	var reply ChatReply
	index := make(map[string]int)
	done := false
	scanner := bufio.NewScanner(resp.Body)
	scanner.Buffer(make([]byte, 0, 64*1024), 4*1024*1024)
	for scanner.Scan() {
		line := strings.TrimRight(scanner.Text(), "\r")
		if !strings.HasPrefix(line, "data:") {
			continue
		}
		raw := strings.TrimSpace(strings.TrimPrefix(line, "data:"))
		if raw == "" {
			continue
		}
		var event streamEvent
		if err := json.Unmarshal([]byte(raw), &event); err != nil {
			continue
		}
		switch event.Type {
		case "content":
			reply.Reply += event.Delta
		case "tool_call":
			index[event.ID] = len(reply.Actions)
			reply.Actions = append(reply.Actions, ChatAction{Name: event.Name, OK: true, Summary: "running"})
		case "tool_result":
			if at, ok := index[event.ID]; ok {
				reply.Actions[at].OK = event.OK
				reply.Actions[at].Summary = event.Summary
			}
		case "done":
			if event.Reply != "" {
				reply.Reply = event.Reply
			}
			reply.Mode = event.Mode
			done = true
		case "error":
			code := event.Code
			if code == "" {
				code = CodeInternal
			}
			message := event.Message
			if message == "" {
				message = "the agent failed"
			}
			return ChatReply{}, &Error{Code: code, Message: message}
		}
	}
	if err := scanner.Err(); err != nil {
		return ChatReply{}, c.transportError(parent, ctx, err)
	}
	if !done {
		return ChatReply{}, &Error{Code: CodeInternal, Message: "the stream ended before the reply was complete"}
	}
	if strings.TrimSpace(reply.Reply) == "" {
		reply.Reply = "The agent returned no text."
	}
	return reply, nil
}

type streamEvent struct {
	Type    string `json:"type"`
	Delta   string `json:"delta"`
	Reply   string `json:"reply"`
	Mode    string `json:"mode"`
	Name    string `json:"name"`
	ID      string `json:"id"`
	OK      bool   `json:"ok"`
	Summary string `json:"summary"`
	Code    string `json:"code"`
	Message string `json:"message"`
}

func (c *Client) do(parent context.Context, method, path string, body, out any) error {
	ctx, cancel := context.WithTimeout(parent, c.timeout)
	defer cancel()

	var payload io.Reader
	if body != nil {
		data, err := json.Marshal(body)
		if err != nil {
			return err
		}
		payload = bytes.NewReader(data)
	}
	req, err := http.NewRequestWithContext(ctx, method, c.base+"/api"+path, payload)
	if err != nil {
		return err
	}
	req.Header.Set("Accept", "application/json")
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}

	resp, err := c.http.Do(req)
	if err != nil {
		return c.transportError(parent, ctx, err)
	}
	defer resp.Body.Close()

	data, err := io.ReadAll(io.LimitReader(resp.Body, maxResponseBytes))
	if err != nil {
		return c.transportError(parent, ctx, err)
	}
	if resp.StatusCode >= http.StatusMultipleChoices {
		return parseError(resp.StatusCode, data)
	}
	if out == nil {
		return nil
	}
	if err := json.Unmarshal(data, out); err != nil {
		return &Error{
			Status:  resp.StatusCode,
			Code:    CodeInternal,
			Message: "the API returned an unreadable response: " + err.Error(),
		}
	}
	return nil
}

func (c *Client) transportError(parent, ctx context.Context, err error) error {
	if parent.Err() != nil {
		return parent.Err()
	}
	if errors.Is(ctx.Err(), context.DeadlineExceeded) {
		return &Error{
			Code:    CodeUnavailable,
			Message: fmt.Sprintf("no response from %s after %s", c.base, c.timeout),
		}
	}
	var uerr *url.Error
	if errors.As(err, &uerr) {
		err = uerr.Err
	}
	return &Error{
		Code:    CodeUnavailable,
		Message: fmt.Sprintf("could not connect to %s: %v", c.base, err),
	}
}
