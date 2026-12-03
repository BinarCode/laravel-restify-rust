<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters;

use Binaryk\LaravelRestify\Filters\AdvancedFilter;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Illuminate\Http\Request;

/**
 * A plain advanced filter with meta, that reads a key of the payload besides `value`: the votes compared with the
 * payload's `operator`, `>=` by default.
 */
class VotesFilter extends AdvancedFilter
{
    public function filter(RestifyRequest $request, $query, $value)
    {
        $operator = in_array($this->rest('operator'), ['>=', '<=', '='], true) ? $this->rest('operator') : '>=';

        $query->where('votes', $operator, (int) $value);
    }

    public function meta(): array
    {
        return [
            'operators' => ['>=', '<=', '='],
        ];
    }

    public function rules(Request $request): array
    {
        return [];
    }
}
