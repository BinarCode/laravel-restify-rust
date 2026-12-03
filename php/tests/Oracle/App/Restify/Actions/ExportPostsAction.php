<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions;

use Binaryk\LaravelRestify\Actions\Action;
use Binaryk\LaravelRestify\Http\Requests\ActionRequest;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Illuminate\Http\JsonResponse;

/**
 * A standalone action: it runs without models and validates its payload, as the actions guide teaches.
 */
class ExportPostsAction extends Action
{
    public function rules(): array
    {
        return [
            'format' => ['required', 'in:csv,json'],
        ];
    }

    public function handle(ActionRequest $request): JsonResponse
    {
        $request->validate($this->rules());

        return data([
            'format' => $request->input('format'),
            'titles' => Post::query()->orderBy('id')->pluck('title')->all(),
        ]);
    }
}
