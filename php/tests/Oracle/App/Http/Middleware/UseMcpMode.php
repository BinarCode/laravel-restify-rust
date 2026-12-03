<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Http\Middleware;

use Closure;
use Illuminate\Http\Request;

/**
 * Serves an MCP route in the given `restify.mcp.mode` and read-only setting.
 *
 * Test wiring only: a real application has one MCP mode, from its config. The oracle records every mode, so each
 * mode gets its own URL.
 */
class UseMcpMode
{
    public function handle(Request $request, Closure $next, string $mode = 'wrapper', string $readOnly = 'false'): mixed
    {
        config([
            'restify.mcp.mode' => $mode,
            'restify.mcp.read_only' => $readOnly === 'read-only',
        ]);

        return $next($request);
    }
}
