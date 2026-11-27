package api

import (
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

func (c *Client) Chat(ctx context.Context, message string) (ChatReply, error) {
	var out ChatReply
	err := c.do(ctx, http.MethodPost, "/chat", chatRequest{Message: message}, &out)
	return out, err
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
