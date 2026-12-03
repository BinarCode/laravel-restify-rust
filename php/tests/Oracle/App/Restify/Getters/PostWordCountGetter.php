<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Getters;

use Binaryk\LaravelRestify\Getters\Getter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;

/**
 * A show getter: counts the words of the post in the URL.
 */
class PostWordCountGetter extends Getter
{
    public static $uriKey = 'word-count';

    public function handle(Request $request, Post $post): JsonResponse
    {
        return data(['words' => str_word_count((string) $post->body)]);
    }
}
