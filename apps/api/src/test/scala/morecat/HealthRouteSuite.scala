package morecat

import zio.http.*
import zio.test.*

object HealthRouteSuite extends ZIOSpecDefault:
  def spec =
    test("GET /health returns HTTP 200") {
      Main.routes.run(Method.GET, Path.decode("/health")).map { response =>
        assertTrue(response.status == Status.Ok)
      }
    }
