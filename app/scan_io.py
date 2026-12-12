"""Run provider I/O in the current task so cancellation and context propagate."""


import asyncio


async def limited_thread(slots, callback, *args):
    async with slots:
        return await asyncio.to_thread(callback, *args)


async def scoped_thread(context, callback, *args):
    with context:
        return await asyncio.to_thread(callback, *args)


async def drive(request):
    done, pending = request.step(None, None)
    while not done:
        try:
            result = await pending
        except Exception as error:
            done, pending = request.step(None, error)
        else:
            done, pending = request.step(result, None)
    return pending
