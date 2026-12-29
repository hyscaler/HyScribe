# 0042: User switching

Status: Proposed (2026-12-29)

## Context

Whoever looks after a site needs to see it as one of its users does: a customer's account, an author's editor. On WordPress the plugin User Switching does it with `wp_set_auth_cookie()` and a cookie that leads back. An extension cannot do it on HyScribe: `users::start_session` signs in only an account the extension just made, as an extension that signs in any user can become any user. The host therefore does it, where it can check the rights itself.

## Decision

- `USER_SWITCHING=on` in `.env` turns it on. It is off by default, and off there is no link, no action and no change to any screen. It works in primary mode only, as shadow mode has no sessions.
- `/hs-login?action=switch_to_user&user_id=<id>` and `?action=switch_to_olduser` do it, a link or a form, under the plugin's action names and nonces (`switch_to_user_<id>`, `switch_to_olduser_<id>`). HyScribe's nonces take the user, the session's token and the action, so a link works for one target in one session. Only the login cookie counts: an API client's key, a password in a header and a REST request reach no switch.
- A switch needs `edit_user` on the target, every extension's filter included, and `edit_users` as stored. The target may hold no capability the person lacks, whatever the roles are called: every capability the target holds from any role or of their own is compared as stored, then every capability a role or either user names is compared as `has_cap()` answers it for both. Only administrators may switch to administrators. Nobody switches to themselves, and a switched person switches back before switching again.
- The switched session is a session of the target like any other in `sessions/` (ADR 0011), with a record of the person: their ID, whether they were remembered, and hashes of their session's token, of their password's stored hash and of the token that leads back. It expires no later than their own.
- The record is checked on every request, not only at the return. The switched session lets its bearer in only while switching is on, the person's account exists with the same password, their own session is neither over nor ended, they still hold `edit_users`, they may still edit the target through every extension's filter, and they still hold all the target holds as stored. A target made an administrator meanwhile, or a person who lost their role, ends the switch.
- The way back is the cookie `hyscribe_switch_back_<hash>`, `HttpOnly`, `SameSite=Lax`, `Secure` on https and sent to the login screen only. It is made as the login cookies are, over the person's login, their password fragment and a token of its own, signed with a key made from the `logged_in` salt that no login cookie uses, so neither stands for the other. The token opens nothing but the return from the one switched session whose record holds its hash.
- The return ends the switched session and gives the person's own session a new token in one step under the store's lock, so of two returns one succeeds, and no cookie from before works after. Logging out while switched ends both sessions.
- A switched person is kept from what is the target's own: a new password or email address on the profile, its pending address, "Log Out Everywhere Else", a password reset mail, every export of personal data, the same fields through the REST API, and through an extension `update_own_account`'s password and address, `update_login` for the current user and `start_session`. The profile leaves those fields and the application passwords out; HyScribe has no form or route that makes or revokes an application password. Another user's form stays as the person's rights make it, as they could use it before.
- Each switch, return, logout while switched and refusal of a logged in person is a line of `logs/hyscribe.log`: the time, what happened, both users by ID and login, and the client's address (ADR 0031). A login is quoted and escaped, so it cannot start a line of its own. No token, cookie or nonce is logged. A refused visitor is not logged, as anyone could fill the log.
- The links are "Switch To" on the Users list and on Edit User, and "Switch back to" the person in the toolbar's account menu and in a notice on every hs-admin screen. The toolbar shows on the front end for a switched person whatever the target chose.
- The hooks `clear_auth_cookie`, `set_auth_cookie` and `set_logged_in_cookie` fire as for a login, and then the plugin's `switch_to_user` or `switch_back_user`, with both IDs and its two tokens empty. `wp_login` does not fire. "Switch To" is added after `user_row_actions` ran, so no extension is handed its nonce. The host refuses to make, print or verify a nonce for an extension when the action starts with `switch_to_user_` or `switch_to_olduser_`.

## Consequences

- Nothing is written to the database: PHP WordPress keeps sessions in `session_tokens`, HyScribe in files, and a switch adds no option, table or meta (ADR 0003).
- The login screen after a logout offers no way back, as the plugin's does. The way back would have to outlive the logout, and whoever uses the browser next could take it.
- A capability that only a filter grants, that no role and neither user names, cannot be found to compare. The person must trust the extensions of the site for it, as for every other check they filter.
- A secret an extension keeps for its users and shows on a page of its own is not known to the host and is shown to a switched person as to the user.
- An extension has no call for the URL of a switch. It would need a permission, an SDK version and a rule about where a nonce that acts as another user may be printed.
