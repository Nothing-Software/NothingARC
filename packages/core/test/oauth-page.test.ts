import { describe, expect, test } from "bun:test"
import { OauthCallbackPage } from "../src/oauth/page"

describe("OauthCallbackPage", () => {
  test("renders a neutral page when sign-in is cancelled", () => {
    const html = OauthCallbackPage.cancelled({ provider: "Poe" })

    expect(html).toContain("Authorization cancelled")
    expect(html).toContain("You didn't connect ARC to Poe.")
    expect(html).toContain('data-status="cancelled"')
    expect(html).not.toContain("Authorization failed")
    expect(html).not.toContain("<script>")
  })

  test("brands the callback and its success message as ARC", () => {
    const html = OauthCallbackPage.success({ provider: "ChatGPT", autoClose: false })
    expect(html).toContain("<title>Authorization successful · ARC</title>")
    expect(html).toContain("ARC is now connected to ChatGPT.")
    expect(html).toContain('viewBox="0 0 100 100"')
    expect(html).not.toContain("OpenCode")
  })

  test("escapes bootstrap options embedded in the inline script", () => {
    const html = OauthCallbackPage.bootstrap({
      provider: `xAI</script><script>alert("provider")</script>`,
      tokenPath: `/token</script><script>alert("path")</script>`,
    })

    expect(html.match(/<\/script>/g)).toHaveLength(1)
    expect(html).toContain(`xAI\\u003c/script>\\u003cscript>alert(\\\"provider\\\")\\u003c/script>`)
    expect(html).toContain(`/token\\u003c/script>\\u003cscript>alert(\\\"path\\\")\\u003c/script>`)
  })
})
