package ui

import (
	"net/http"
	"net/http/cookiejar"
)

func cookieJar() http.CookieJar { j, _ := cookiejar.New(nil); return j }
