package api

import (
	"encoding/json"
	"fmt"
	"net/http"
	"strings"
)

const (
	CodeInvalidRequest    = "invalid_request"
	CodeNotFound          = "not_found"
	CodeConflict          = "conflict"
	CodeRunInProgress     = "run_in_progress"
	CodeNothingToUndo     = "nothing_to_undo"
	CodeTestAlreadyOpened = "test_already_opened"
	CodeRateLimited       = "rate_limited"
	CodeUnavailable       = "unavailable"
	CodeInternal          = "internal"
)

type Error struct {
	Status  int
	Code    string
	Message string
}

func (e *Error) Error() string {
	return e.Code + ": " + e.Message
}

func (e *Error) Hint() string {
	switch e.Code {
	case CodeInvalidRequest:
		return "Check the submitted values and try again."
	case CodeNotFound:
		return "Check the identifier. List versions with ris versions."
	case CodeConflict:
		return "The ris state does not allow this action. Re-read the state with ris status."
	case CodeRunInProgress:
		return "Wait for the active run to finish. Its progress is in the Runs tab."
	case CodeNothingToUndo:
		return "There is no improvement to undo. Check versions with ris versions."
	case CodeTestAlreadyOpened:
		return "The sealed test set already opened and cannot be opened again."
	case CodeRateLimited:
		return "Hay demasiadas peticiones seguidas. Espera unos segundos y vuelve a intentarlo."
	case CodeUnavailable:
		return "Check that ris is running or set RSI_URL to the right address."
	default:
		return "The server could not complete the request. Check its logs."
	}
}

type errorEnvelope struct {
	Error   json.RawMessage `json:"error"`
	Code    string          `json:"code"`
	Message string          `json:"message"`
}

type errorBody struct {
	Code    string `json:"code"`
	Message string `json:"message"`
}

func parseError(status int, body []byte) *Error {
	e := &Error{Status: status}
	var env errorEnvelope
	if json.Unmarshal(body, &env) == nil {
		e.Code, e.Message = env.Code, env.Message
		var nested errorBody
		var text string
		if json.Unmarshal(env.Error, &nested) == nil && nested.Code+nested.Message != "" {
			e.Code, e.Message = nested.Code, nested.Message
		} else if json.Unmarshal(env.Error, &text) == nil && text != "" {
			e.Message = text
		}
	}
	if e.Code == "" {
		e.Code = codeForStatus(status)
	}
	if e.Message == "" {
		e.Message = fallbackMessage(status, body)
	}
	return e
}

func codeForStatus(status int) string {
	switch status {
	case http.StatusNotFound:
		return CodeNotFound
	case http.StatusConflict:
		return CodeConflict
	case http.StatusTooManyRequests:
		return CodeRateLimited
	case http.StatusServiceUnavailable:
		return CodeUnavailable
	}
	if status >= http.StatusInternalServerError {
		return CodeInternal
	}
	return CodeInvalidRequest
}

func fallbackMessage(status int, body []byte) string {
	text := strings.TrimSpace(string(body))
	if text != "" && len(text) <= 200 && !strings.ContainsAny(text, "\r\n{}<") {
		return text
	}
	return fmt.Sprintf("the API responded with HTTP %d", status)
}
