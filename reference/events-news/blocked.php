<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/events-news/golden.sh: requests to other
// hosts are blocked, as HyScribe's are while HTTP_OUTBOUND is off.
define( 'WP_HTTP_BLOCK_EXTERNAL', true );
