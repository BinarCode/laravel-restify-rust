<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Http\Middleware;

use Closure;
use Illuminate\Http\Request;

/**
 * A repository middleware: refuses a request that carries the `x-locked` header.
 */
class RefuseLockedRequests
{
    public function handle(Request $request, Closure $next): mixed
    {
        if ($request->hasHeader('x-locked')) {
            abort(423, 'The labels are locked.');
        }

        return $next($request);
    }
}
